use glam::{Mat4, Vec3};

/// What a camera, the sun or a lamp sees, to leave out what is outside.
pub(crate) struct Sight {
    /// Its sides, as the direction inwards and how far the centre of the scene is inside.
    sides: [(Vec3, f32); 6],
}

/// A ball around a thing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ball {
    pub(crate) middle: Vec3,
    pub(crate) radius: f32,
}

impl Sight {
    /// `matrix` goes from the scene to the picture.
    pub(crate) fn new(matrix: Mat4) -> Self {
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
        Self { sides }
    }

    /// Whether some of the ball may be seen. What is not a number may.
    pub(crate) fn sees(&self, ball: Ball) -> bool {
        let is_out =
            |(inwards, start): &(Vec3, f32)| inwards.dot(ball.middle) + start < -ball.radius;
        !self.sides.iter().any(is_out)
    }
}

impl Ball {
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
        let sight = Sight::new(view_projection(&camera, 1.0));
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

        let camera = place(Projection::Orthographic { height: 4.0 });
        let sight = Sight::new(view_projection(&camera, 1.0));
        assert!(sees(&sight, 2.9, -2.9, -10.0));
        assert!(!sees(&sight, 3.1, 0.0, -10.0));
    }
}
