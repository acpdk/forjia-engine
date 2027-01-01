use std::cell::OnceCell;

use forja_schema::Camera;
use glam::{Mat4, Vec3};

use crate::device::Device;
use crate::kept::{KeptMaps, Map};
use crate::shadows::{SIDE, ShadowMap, look_from, range_of};
use crate::still::StillMaps;
use crate::view::create_map;
use crate::{Frame, Item};

/// Metres around the middle of what a camera sees near it where the rain knows what has a roof.
const REACH: f32 = 48.0;

/// What the rain sees from above.
#[derive(Default)]
pub(crate) struct RainMap {
    /// Made when it first rains.
    texture: OnceCell<wgpu::TextureView>,
    pub(crate) all: KeptMaps,
    pub(crate) still: StillMaps,
}

impl RainMap {
    pub(crate) fn texture(&self, device: &Device) -> &wgpu::TextureView {
        self.texture.get_or_init(|| create_map(device, (SIDE, SIDE)))
    }
}

/// Whether something may be wet.
pub(crate) fn wets(frame: &Frame) -> bool {
    frame.look.as_ref().and_then(|look| look.rain).is_some_and(|rain| rain.wet > 0.0)
}

/// The map of what the rain sees of `items`. Beyond it everything gets wet.
pub(crate) fn map_of(camera: &Camera, items: &[Item]) -> Option<Map> {
    let (lowest, highest) = range_of(items, Vec3::ZERO, Vec3::Y)?;
    let place = Vec3::from(camera.position);
    let ahead = (Vec3::from(camera.target) - place).with_y(0.0).normalize_or_zero();
    let middle = place + ahead * (REACH * 0.6);
    (lowest < highest).then(|| {
        let ShadowMap { matrix, origin, .. } = look_from(Vec3::Y, middle, REACH, (lowest, highest));
        Map { corner: (0, 0), side: SIDE, matrix, origin: Some(origin) }
    })
}

/// The texture, and the way from the scene to it.
pub(crate) type FromAbove<'a> = (&'a wgpu::TextureView, Mat4);
