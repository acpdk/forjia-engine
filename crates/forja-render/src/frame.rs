use forja_schema::{Camera, FAR_METRES, NEAR_METRES, Projection};
use glam::camera::rh::{proj::directx, view};
use glam::{Mat4, Vec3};

/// What one picture shows.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Colour behind everything, linear RGB.
    pub background: [f32; 3],
    /// Point of view.
    pub camera: Camera,
    /// Everything to draw as a box.
    pub boxes: Vec<Box3>,
    /// Everything to draw as a model.
    pub models: Vec<PlacedModel>,
}

/// A model to draw, as large as fits in a box without changing its proportions.
#[derive(Clone, Debug)]
pub struct PlacedModel {
    /// Its name when it was loaded. Without a model of that name the box is drawn.
    pub model: String,
    /// The box. White leaves the colours of the model as they are.
    pub place: Box3,
    /// How the model is turned, as a unit quaternion: x, y, z, w.
    pub rotation: [f32; 4],
}

/// A box to draw.
#[derive(Clone, Copy, Debug)]
pub struct Box3 {
    /// Centre, in metres.
    pub position: [f32; 3],
    /// Full width, height and depth, in metres.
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
        let matrix = view_projection(&self.camera, width as f32 / height as f32);
        to_bytes(&[&matrix.to_cols_array()[..], &self.eye()].concat())
    }

    /// Where the camera is, then 1; or the direction towards it, then 0, when it has no place.
    fn eye(&self) -> [f32; 4] {
        let position = Vec3::from(self.camera.position);
        match self.camera.projection {
            Projection::Perspective { .. } => position.extend(1.0),
            Projection::Orthographic { .. } => {
                (position - Vec3::from(self.camera.target)).normalize_or_zero().extend(0.0)
            }
        }
        .to_array()
    }

    /// How far in front of the camera a point is.
    pub(crate) fn distance(&self, point: [f32; 3]) -> f32 {
        let eye = Vec3::from(self.camera.position);
        (Vec3::from(point) - eye).dot(Vec3::from(self.camera.target) - eye)
    }

    /// Position, size and colour of each box, as the shader's vertex attributes expect them.
    pub(crate) fn box_bytes(boxes: &[Box3]) -> Vec<u8> {
        let fields = boxes.iter().flat_map(|item| [item.position, item.size, item.color]);
        to_bytes(&fields.flatten().collect::<Vec<f32>>())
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

pub(crate) fn to_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}
