use forja_core::{Body, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Parts of a metre in which places are told, about a millimetre.
const PLACES: f32 = 1_024.0;
/// Parts of a metre per second, or of a radian per second.
const SPEEDS: f32 = 256.0;
/// Parts of the numbers of a turn, which go from -1 to 1.
const TURNS: f32 = 32_767.0;

/// How something moves, in some twenty bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Motion {
    place: [i32; 3],
    /// Nothing for what is not turned.
    turn: Option<[i16; 3]>,
    speed: Option<[i32; 3]>,
    spin: Option<[i32; 3]>,
}

impl Motion {
    pub(crate) fn of(body: &Body) -> Self {
        // The fourth number is worked out from the others when it is not negative.
        let turn = body.rotation.normalize();
        let turn = if turn.w < 0.0 { -turn } else { turn };
        Self {
            place: whole(body.position, PLACES),
            turn: some(turn.xyz().to_array().map(|it| (it * TURNS).round() as i16)),
            speed: some(whole(body.velocity, SPEEDS)),
            spin: some(whole(body.spin, SPEEDS)),
        }
    }

    /// The same told from another place, near which the numbers are small. Adding it again gives back the same.
    pub(crate) fn seen_from(mut self, origin: [i32; 3]) -> Self {
        for (one, origin) in self.place.iter_mut().zip(origin) {
            *one = one.wrapping_sub(origin);
        }
        self
    }

    pub(crate) fn back_from(self, origin: [i32; 3]) -> Self {
        self.seen_from(origin.map(i32::wrapping_neg))
    }

    /// Of what rests at an origin.
    pub(crate) fn from(origin: [i32; 3]) -> Self {
        Self { place: origin, ..Self::default() }
    }

    /// Of what rests at `place`.
    pub(crate) fn at(place: Vec3) -> Self {
        Self { place: whole(place, PLACES), ..Self::default() }
    }

    pub(crate) fn origin(self) -> [i32; 3] {
        self.place
    }

    pub(crate) fn place(self) -> Vec3 {
        real(self.place, PLACES)
    }

    pub(crate) fn speed(self) -> Vec3 {
        real(self.speed.unwrap_or_default(), SPEEDS)
    }

    /// Where it will be if it goes on for `seconds`.
    pub(crate) fn later(mut self, seconds: f32) -> Self {
        let passes = whole(self.speed() * seconds, PLACES);
        for (place, more) in self.place.iter_mut().zip(passes) {
            *place = place.wrapping_add(more);
        }
        self
    }

    /// Whether it will be in the same place.
    pub(crate) fn is_still(self) -> bool {
        self.speed.is_none() && self.spin.is_none()
    }

    pub(crate) fn put(self, body: &mut Body) {
        body.position = self.place();
        body.velocity = self.speed();
        body.spin = real(self.spin.unwrap_or_default(), SPEEDS);
        let [x, y, z] = self.turn.unwrap_or_default().map(|it| f32::from(it) / TURNS);
        let rest = (1.0 - x * x - y * y - z * z).max(0.0).sqrt();
        body.rotation = Quat::from_xyzw(x, y, z, rest).normalize();
    }

    /// How wrong, in metres, is what `self`, told `seconds` ago, makes believe, when it really is `now`.
    pub(crate) fn error(self, now: Self, seconds: f32) -> f32 {
        // A wrong speed soon is a wrong place, and a wrong turn is seen as if it were one.
        let turned = self.turn.unwrap_or_default().into_iter().zip(now.turn.unwrap_or_default());
        let turned = turned.map(|(one, other)| (f32::from(one) - f32::from(other)).abs() / TURNS);
        let believed = self.place() + self.speed() * seconds;
        (believed - now.place()).length()
            + (self.speed() - now.speed()).length() * 0.1
            + turned.sum::<f32>() * 0.3
    }
}

fn whole(numbers: Vec3, parts: f32) -> [i32; 3] {
    numbers.to_array().map(|it| (it * parts).round() as i32)
}

fn real(numbers: [i32; 3], parts: f32) -> Vec3 {
    Vec3::from(numbers.map(|it| it as f32 / parts))
}

fn some<T: Default + PartialEq>(numbers: T) -> Option<T> {
    (numbers != T::default()).then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motion_comes_back_nearly_equal_in_few_bytes() {
        let body = Body {
            position: Vec3::new(1_203.25, 0.5, -803.3),
            rotation: Quat::from_euler(forja_core::EulerRot::XYZ, 1.0, 3.0, -0.4),
            velocity: Vec3::new(5.0, 0.0, -3.1),
            spin: Vec3::new(0.0, 2.0, 0.0),
            ..Body::default()
        };
        let motion = Motion::of(&body);
        let origin =
            Motion::of(&Body { position: Vec3::new(1_210.0, 0.0, -800.0), ..body.clone() });
        let told = motion.seen_from(origin.origin());
        assert!(postcard::to_allocvec(&told).unwrap().len() <= 28);
        assert_eq!(told.back_from(origin.origin()), motion);
        let mut read = Body::default();
        motion.put(&mut read);
        assert!(read.position.distance(body.position) < 0.001);
        assert!(read.rotation.angle_between(body.rotation) < 0.001);
        assert!(
            read.velocity.distance(body.velocity) < 0.01 && read.spin.distance(body.spin) < 0.01
        );
        assert_eq!(Motion::of(&read), motion, "what is told twice is the same");
    }

    #[test]
    fn what_goes_on_as_it_was_told_has_no_error() {
        let at = |x: f32, speed: f32| {
            Motion::of(&Body {
                position: Vec3::X * x,
                velocity: Vec3::X * speed,
                ..Body::default()
            })
        };
        assert!(at(0.0, 5.0).error(at(5.0, 5.0), 1.0) < 0.01);
        assert!(at(0.0, 5.0).error(at(4.0, 5.0), 1.0) > 0.9);
        assert!(at(0.0, 5.0).error(at(5.0, 0.0), 1.0) > 0.4);
    }
}
