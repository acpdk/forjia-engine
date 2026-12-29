use glam::{Quat, Vec2, Vec3};

/// Takes the pixels of a puppet to the level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    /// Where its feet are.
    feet: Vec3,
    /// Where one pixel to its right goes, and one up.
    right: Vec3,
    up: Vec3,
}

impl Stand {
    /// A puppet of `height` pixels in a box of `size` with its middle in `position`: it takes the
    /// height of the box and stands at its bottom.
    pub fn new(
        (position, rotation, size): (Vec3, Quat, Vec3),
        height: f32,
        is_flipped: bool,
    ) -> Self {
        let up = rotation * Vec3::Y;
        let pixel = size.y / height;
        let side = if is_flipped { -pixel } else { pixel };
        Self {
            feet: position - up * (size.y / 2.0),
            right: rotation * Vec3::X * side,
            up: up * pixel,
        }
    }

    /// Where a point of the puppet is.
    pub fn place(&self, point: Vec2) -> Vec3 {
        self.feet + self.turn(point)
    }

    /// Where a direction of the puppet goes, as long as it is there.
    pub fn turn(&self, direction: Vec2) -> Vec3 {
        self.right * direction.x + self.up * direction.y
    }
}
