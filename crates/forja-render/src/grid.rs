use forja_schema::{Camera, Projection};
use glam::camera::rh::view;
use glam::{Quat, Vec3};

use crate::Item;

/// Added before rounding, so that what falls right between two pixels always takes the same one.
const TIE: f32 = 0.001;

/// The pixels of a small picture, seen from a camera where size does not change with distance.
/// Things keep their exact place in the rules and take a whole pixel only when they are drawn.
pub(crate) struct Grid {
    right: Vec3,
    up: Vec3,
    pixels_per_metre: f32,
    eye: Vec3,
    /// Width and height of the picture, then 1.
    size: Vec3,
}

impl Grid {
    /// Moves `camera` to a whole pixel. Nothing with a perspective camera, which has no grid.
    pub(crate) fn snap(camera: &mut Camera, (width, height): (u32, u32)) -> Option<Self> {
        let Projection::Orthographic { height: metres } = camera.projection else { return None };
        let (eye, target) = (Vec3::from(camera.position), Vec3::from(camera.target));
        let view = view::look_at_mat4(eye, target, Vec3::Y);
        let size = Vec3::new(width as f32, height as f32, 1.0);
        let mut grid = Self {
            right: view.row(0).truncate(),
            up: view.row(1).truncate(),
            pixels_per_metre: size.y / metres,
            eye: Vec3::ZERO,
            size,
        };
        let move_by = grid.to_metres(to_whole(grid.pixel_of(eye)));
        grid.eye = eye + move_by;
        camera.position = grid.eye.into();
        camera.target = (target + move_by).into();
        Some(grid)
    }

    /// How far to move `item`, a flat image, so that its top left corner starts a pixel. In the
    /// units of the graphics card, where the picture measures 2 by 2; the last number says nothing.
    pub(crate) fn offset_of(&self, item: &Item) -> Vec3 {
        let [width, height, _] = item.size;
        let corner = Vec3::new(-width / 2.0, height / 2.0, 0.0);
        self.offset_of_point(Vec3::from(item.position) + Quat::from_array(item.rotation) * corner)
    }

    /// The same in metres of the scene.
    pub(crate) fn step_of(&self, item: &Item) -> Vec3 {
        self.to_metres(self.offset_of(item) * self.size / 2.0)
    }

    /// The same for a point, in the units of the graphics card.
    pub(crate) fn offset_of_point(&self, point: Vec3) -> Vec3 {
        let middle = self.size / 2.0;
        to_whole(self.pixel_of(point - self.eye) + middle) / middle
    }

    fn pixel_of(&self, point: Vec3) -> Vec3 {
        Vec3::new(point.dot(self.right), point.dot(self.up), 0.0) * self.pixels_per_metre
    }

    fn to_metres(&self, pixels: Vec3) -> Vec3 {
        (self.right * pixels.x + self.up * pixels.y) / self.pixels_per_metre
    }
}

/// What to add to `pixel` to get the nearest whole one.
fn to_whole(pixel: Vec3) -> Vec3 {
    (pixel + Vec3::splat(0.5 + TIE)).floor() - pixel
}
