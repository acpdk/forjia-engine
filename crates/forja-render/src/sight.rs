use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use glam::{Mat4, Vec3, Vec4};

use crate::Item;

/// What a camera, the sun or a lamp sees, to leave out what is outside.
pub(crate) struct Sight {
    /// Its sides, as the direction inwards and how far the centre of the scene is inside.
    sides: [(Vec3, f32); 6],
    /// How far away a place is, as the direction and where the scene begins; always 1 without
    /// perspective.
    away: (Vec3, f32),
    /// Pixels of one metre that is 1 away.
    pixels: f32,
    /// Nothing for every thing, or whether it sees only what is still or only the rest.
    only_still: Option<bool>,
}

/// A ball around a thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ball {
    pub(crate) middle: Vec3,
    pub(crate) radius: f32,
}

/// From where a picture is seen, whatever the way it looks.
#[derive(Clone, Copy, Default)]
pub(crate) struct Eye {
    pub(crate) position: Vec3,
    /// Pixels of one metre that is 1 away.
    pub(crate) pixels: f32,
    pub(crate) has_perspective: bool,
}

impl Sight {
    /// `matrix` goes from the scene to a picture with `height` pixels from top to bottom.
    pub(crate) fn new(matrix: Mat4, height: u32) -> Self {
        let [x, y, z, w] = [0, 1, 2, 3].map(|index| {
            let row = matrix.row(index);
            (row.truncate(), row.w)
        });
        let add = |(a, from): (Vec3, f32), (b, to): (Vec3, f32), sign: f32| {
            (a + b * sign, from + to * sign)
        };
        let sides =
            [add(w, x, 1.0), add(w, x, -1.0), add(w, y, 1.0), add(w, y, -1.0), z, add(w, z, -1.0)];
        let sides = sides.map(|(inwards, start)| {
            let length = inwards.length();
            (inwards / length, start / length)
        });
        let pixels = y.0.length() * height as f32 / 2.0;
        Self { sides, away: w, pixels, only_still: None }
    }

    /// The same, but only for the things that are still, or for the others.
    pub(crate) fn only(self, still: bool) -> Self {
        Self { only_still: Some(still), ..self }
    }

    /// Only what `part` sees too, as large as here.
    pub(crate) fn within(self, part: &Self) -> Self {
        Self { sides: part.sides, ..self }
    }

    /// Whether it sees only what is still.
    pub(crate) fn is_only_still(&self) -> bool {
        self.only_still == Some(true)
    }

    /// Whether some of the ball may be seen. What is not a number may.
    pub(crate) fn sees(&self, ball: Ball) -> bool {
        let is_out =
            |(inwards, start): &(Vec3, f32)| inwards.dot(ball.middle) + start < -ball.radius;
        !self.sides.iter().any(is_out)
    }

    /// Whether far things look as large as near ones.
    pub(crate) fn is_flat(&self) -> bool {
        self.away.0 == Vec3::ZERO
    }

    /// How far away a place is, as a direction and where the scene begins, and the pixels of one metre
    /// that is 1 away.
    pub(crate) fn scale(&self) -> (Vec4, f32) {
        let (forwards, start) = self.away;
        (forwards.extend(start), self.pixels)
    }

    /// Pixels that one metre of the ball takes where it is nearest; without end when the camera is
    /// inside.
    pub(crate) fn pixels_of_metre(&self, ball: Ball) -> f32 {
        let (forwards, start) = self.away;
        let away = forwards.dot(ball.middle) + start - ball.radius * forwards.length();
        if away > 0.0 { self.pixels / away } else { f32::INFINITY }
    }
}

/// Things to draw together, in the order of their bytes.
#[derive(Default)]
pub(crate) struct Places {
    /// What the shaders read.
    pub(crate) bytes: Vec<u8>,
    things: Vec<(Ball, u64)>,
    /// How much work each one is, where a box is 1.
    works: Vec<u32>,
    /// Which are still, from when [`Self::tell_still`] says it. Until then none is.
    are_still: Vec<bool>,
}

impl Places {
    /// `mark` changes with everything that its bytes do not say, such as its pose.
    pub(crate) fn push(&mut self, bytes: &[u8], ball: Ball, mark: u64) {
        let mut hasher = DefaultHasher::new();
        (bytes, mark).hash(&mut hasher);
        self.bytes.extend(bytes);
        self.things.push((ball, hasher.finish()));
        self.works.push(1);
    }

    /// Adds things that are ready, with the bytes and the work of each one.
    pub(crate) fn extend(&mut self, bytes: &[u8], things: &[(Ball, u64)], work: u32) {
        self.bytes.extend(bytes);
        self.things.extend(things);
        self.works.resize(self.things.len(), work);
    }

    /// Says how much work the last one is.
    pub(crate) fn set_work(&mut self, work: u32) {
        if let Some(last) = self.works.last_mut() {
            *last = work;
        }
    }

    /// The ball around each thing, and a number that changes with all that it is.
    pub(crate) fn things(&self) -> impl Iterator<Item = (Ball, u64)> + '_ {
        self.things.iter().copied()
    }

    /// `is_still` answers for the number of each thing.
    pub(crate) fn tell_still(&mut self, is_still: impl Fn(u64) -> bool) {
        self.are_still = self.things.iter().map(|(_, mark)| is_still(*mark)).collect();
    }

    pub(crate) fn is_still(&self, place: u32) -> bool {
        self.are_still.get(place as usize) == Some(&true)
    }

    /// The work of all that is still in sight.
    pub(crate) fn still_work(&self, sight: &Sight) -> u32 {
        let all = self.things.iter().zip(&self.works).zip(&self.are_still);
        let still = all.filter(|(((ball, _), _), is_still)| **is_still && sight.sees(*ball));
        still.fold(0, |sum, ((_, work), _)| sum.saturating_add(*work))
    }

    pub(crate) fn count(&self) -> u32 {
        u32::try_from(self.things.len()).unwrap_or(u32::MAX)
    }

    /// The things of `range` in sight, with those that follow each other together.
    pub(crate) fn seen(&self, range: Range<u32>, sight: &Sight) -> Vec<Range<u32>> {
        let mut found: Vec<Range<u32>> = Vec::new();
        for place in range {
            let is_wanted = sight.only_still.is_none_or(|it| it == self.is_still(place));
            let ball = self.things.get(place as usize).map(|(ball, _)| *ball);
            if !is_wanted || !ball.is_some_and(|ball| sight.sees(ball)) {
                continue;
            }
            let after = place.saturating_add(1);
            match found.last_mut() {
                Some(last) if last.end == place => last.end = after,
                _ => found.push(place..after),
            }
        }
        found
    }

    /// The ball around a thing.
    pub(crate) fn ball(&self, place: u32) -> Option<Ball> {
        self.things.get(place as usize).map(|(ball, _)| *ball)
    }

    /// Adds to `hasher` everything in sight.
    pub(crate) fn mark(&self, sight: &Sight, hasher: &mut DefaultHasher) {
        // Those of a group change their order when the camera moves.
        let seen = self.things.iter().filter(|(ball, _)| sight.sees(*ball));
        seen.fold(0_u64, |sum, (_, mark)| sum.wrapping_add(*mark)).hash(hasher);
        // Where what comes next begins.
        u64::MAX.hash(hasher);
    }
}

/// A number that changes with `value`.
pub(crate) fn mark_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

impl Ball {
    /// The one around the box of an entity.
    pub(crate) fn around(item: &Item) -> Self {
        Self { middle: item.position.into(), radius: Vec3::from(item.size).length() / 2.0 }
    }

    /// The one around some points.
    pub(crate) fn of(points: &[Vec3]) -> Self {
        let first = points.first().copied().unwrap_or_default();
        let low = points.iter().copied().fold(first, Vec3::min);
        let high = points.iter().copied().fold(first, Vec3::max);
        Self { middle: low.midpoint(high), radius: low.distance(high) / 2.0 }
    }

    pub(crate) fn touches(self, other: Self) -> bool {
        self.middle.distance(other.middle) <= self.radius + other.radius
    }
}

#[cfg(test)]
mod tests {
    use forja_schema::{Camera, Projection};

    use super::*;
    use crate::frame::view_projection;

    #[test]
    fn sees_what_touches_the_picture_and_nothing_else() {
        // Looks along -Z, as far to the sides as forwards.
        let place =
            |projection| Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
        let camera = place(Projection::Perspective { fov_degrees: 90.0 });
        let sight = Sight::new(view_projection(&camera, 1.0), 100);
        let sees =
            |sight: &Sight, x, y, z| sight.sees(Ball { middle: Vec3::new(x, y, z), radius: 1.0 });
        // The edge is at 45 degrees, so a ball leaves it 1.41 metres beyond.
        for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            assert!(sees(&sight, x * 11.3, y * 11.3, -10.0), "{x} {y}");
            assert!(!sees(&sight, x * 11.5, y * 11.5, -10.0), "{x} {y}");
        }
        assert!(sees(&sight, 0.0, 0.0, 0.8));
        assert!(!sees(&sight, 0.0, 0.0, 1.0));
        assert!(sees(&sight, 0.0, 0.0, -999.0));
        assert!(!sees(&sight, 0.0, 0.0, -1010.0));
        assert!(sees(&sight, f32::NAN, 0.0, 0.0));
        // Ten metres away the picture is 20 metres high.
        let pixels =
            |sight: &Sight, z, radius| sight.pixels_of_metre(Ball { middle: Vec3::Z * z, radius });
        assert!((pixels(&sight, -11.0, 1.0) - 5.0).abs() < 0.001);
        assert_eq!(pixels(&sight, -1.0, 2.0), f32::INFINITY);

        let camera = place(Projection::Orthographic { height: 4.0 });
        let sight = Sight::new(view_projection(&camera, 1.0), 100);
        assert!(sees(&sight, 2.9, -2.9, -10.0));
        assert!(!sees(&sight, 3.1, 0.0, -10.0));
        assert!((pixels(&sight, -11.0, 1.0) - 25.0).abs() < 0.001);
    }
}
