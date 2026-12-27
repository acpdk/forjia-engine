use forja_schema::{Camera, FAR_METRES, NEAR_METRES, Projection, Shape};
use glam::camera::rh::{proj::directx, view};
use glam::{Mat4, Vec3};

/// What one picture shows.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Colour behind everything, linear RGB.
    pub background: [f32; 3],
    /// Point of view.
    pub camera: Camera,
    /// Everything to draw.
    pub items: Vec<Item>,
}

/// One thing to draw.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// What it looks like.
    pub shape: Shape,
    /// Centre, in metres.
    pub position: [f32; 3],
    /// Unit quaternion `x, y, z, w` that turns it.
    pub rotation: [f32; 4],
    /// Full width, height and depth before it turns, in metres.
    pub size: [f32; 3],
    /// Linear RGB.
    pub color: [f32; 3],
}

/// A finished picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Rows from top to bottom, 4 bytes per pixel, sRGB.
    pub rgba: Vec<u8>,
}

impl Frame {
    /// Camera matrix, as the shader's `Camera` expects it.
    pub(crate) fn camera_bytes(&self, width: u32, height: u32) -> Vec<u8> {
        to_bytes(&view_projection(&self.camera, width as f32 / height as f32).to_cols_array())
    }

    /// The boxes and then the round items, as the shader's vertex attributes expect them, and how
    /// many there are of each.
    pub(crate) fn item_bytes(&self) -> (Vec<u8>, u32, u32) {
        let (boxes, round): (Vec<&Item>, Vec<&Item>) =
            self.items.iter().partition(|item| item.shape == Shape::Box);
        let fields: Vec<f32> = boxes.iter().chain(&round).flat_map(|item| item.fields()).collect();
        let count = |items: &[&Item]| u32::try_from(items.len()).unwrap_or(u32::MAX);
        (to_bytes(&fields), count(&boxes), count(&round))
    }
}

impl Item {
    /// Position, rotation, size, colour and shape.
    fn fields(&self) -> impl Iterator<Item = f32> {
        let shape = match self.shape {
            Shape::Box => 0.0,
            Shape::Ball => 1.0,
            Shape::Capsule => 2.0,
        };
        let fields = self.position.into_iter().chain(self.rotation).chain(self.size);
        fields.chain(self.color).chain([shape])
    }
}

/// wgpu shares DirectX's clip space: Y up and depth from 0 to 1.
fn view_projection(camera: &Camera, aspect: f32) -> Mat4 {
    let view = view::look_at_mat4(Vec3::from(camera.position), Vec3::from(camera.target), Vec3::Y);
    let projection = match camera.projection {
        Projection::Perspective { fov_degrees } => {
            directx::perspective(fov_degrees.to_radians(), aspect, NEAR_METRES, FAR_METRES)
        }
        Projection::Orthographic { height } => {
            let (half_width, half_height) = (height * aspect / 2.0, height / 2.0);
            directx::orthographic(
                -half_width,
                half_width,
                -half_height,
                half_height,
                NEAR_METRES,
                FAR_METRES,
            )
        }
    };
    projection.mul_mat4(&view)
}

fn to_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}
