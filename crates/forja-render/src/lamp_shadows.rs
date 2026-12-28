use glam::camera::rh::{proj::directx, view};
use glam::{Mat3, Mat4, Quat, Vec3};

use crate::{Item, PlacedLamp};

/// Most lamps with shadows of one picture.
pub(crate) const MAX_SHADOWS: usize = 16;
/// The same, when each may have maps twice as fine.
const MAX_FINE: usize = 4;
/// Directions that a lamp looks at, with a map for each.
pub(crate) const FACES: usize = 6;
/// Pixels of a side of a fine map, as in `light.wgsl`.
const FINE: u32 = 512;
/// Fine maps across and down in the texture of all of them.
const GRID: (u32, u32) = (4, 6);
/// Pixels around each map that see beyond its part, because the smoothing reads the neighbours. As
/// in `light.wgsl`.
const MARGIN: f32 = 3.0;
/// Nothing closer to a lamp casts a shadow, in metres.
const NEAREST: f32 = 0.02;
/// Of the box of the entity of a lamp, so that what touches the box does cast a shadow.
const INSIDE: f32 = 0.99;

/// Pixels of the texture of all the maps.
pub(crate) const SIZE: (u32, u32) = (GRID.0 * FINE, GRID.1 * FINE);

/// The maps of one lamp.
#[derive(Clone, Copy)]
pub(crate) struct LampShadow {
    pub(crate) maps: [LampMap; FACES],
    /// Where the maps begin for each axis, and which is the first, as `light.wgsl` reads them.
    pub(crate) numbers: [f32; 4],
    /// Pixels of a side of each map.
    pub(crate) side: u32,
}

/// A picture of the depth that a lamp sees towards one side.
#[derive(Clone, Copy)]
pub(crate) struct LampMap {
    pub(crate) matrix: Mat4,
    /// Its left and top pixel in the texture of all the maps.
    pub(crate) corner: (u32, u32),
}

/// Pixels of a side of each map, in a scene with this many lamps that ask for shadows. It does not
/// depend on the camera, so shadows do not change when it moves.
pub(crate) fn side_of(asked: usize) -> u32 {
    if asked <= MAX_FINE { FINE } else { FINE / 2 }
}

impl LampShadow {
    /// `index` counts the lamps with shadows of the picture.
    pub(crate) fn new(PlacedLamp { item, lamp }: &PlacedLamp, index: usize, side: u32) -> Self {
        let position = Vec3::from(item.position);
        let start = extent(item).map(|it| (it * INSIDE).clamp(NEAREST, lamp.reach / 2.0));
        let first = index.saturating_mul(FACES);
        let across = SIZE.0.checked_div(side).unwrap_or(1);
        let maps = std::array::from_fn(|face| {
            let axis = face / 2;
            let sign = if face % 2 == 0 { 1.0 } else { -1.0 };
            let unit = |axis: usize| {
                Vec3::from_array(std::array::from_fn(|it| f32::from(u8::from(it == axis % 3))))
            };
            let (forward, up) = (unit(axis) * sign, unit(axis.saturating_add(1)));
            let near = Vec3::from(start).dot(unit(axis));
            let look = view::look_to_mat4(position, forward, up);
            let cell = u32::try_from(first.saturating_add(face)).unwrap_or(0);
            let corner = |cell: u32| cell.saturating_mul(side);
            LampMap {
                matrix: projection(side, near, lamp.reach).mul_mat4(&look),
                corner: (
                    corner(cell.checked_rem(across).unwrap_or(0)),
                    corner(cell.checked_div(across).unwrap_or(0)),
                ),
            }
        });
        let [x, y, z] = start;
        Self { maps, numbers: [x, y, z, first as f32], side }
    }
}

/// How far the box of an entity goes along each axis of the scene, from its centre.
fn extent(item: &Item) -> [f32; 3] {
    let turn = Mat3::from_quat(Quat::from_array(item.rotation));
    let half = Vec3::from(item.size) / 2.0;
    [0, 1, 2].map(|axis| turn.row(axis).abs().dot(half))
}

/// A square angle, and the margin around it.
fn projection(side: u32, near: f32, far: f32) -> Mat4 {
    let side = side as f32;
    let edge = near * side / (side - 2.0 * MARGIN);
    directx::frustum(-edge, edge, -edge, edge, near, far)
}
