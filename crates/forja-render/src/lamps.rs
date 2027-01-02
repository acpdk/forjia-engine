use forja_schema::Lamp;
use glam::{Mat4, Vec3, Vec4Swizzles};

use crate::PlacedLamp;
use crate::frame::to_bytes;
use crate::lamp_shadows::{LampShadow, MAX_SHADOWS, side_of};

/// Most lamps of one picture, one for each bit of a tile.
pub(crate) const MAX_LAMPS: usize = 128;
/// Pixels of a side of each tile, as in `light.wgsl`.
const TILE: u32 = 32;

/// The lamps of a picture, and which of them reach each tile of it.
pub(crate) struct LampTiles {
    /// Place and reach, colour, and shadow, for each of [`MAX_LAMPS`].
    pub(crate) lamps: Vec<u8>,
    /// How many tiles there are across and down.
    pub(crate) size: (u32, u32),
    /// The lamps of each tile, as 128 bits.
    pub(crate) tiles: Vec<u8>,
    /// The nearest lamps that ask for shadows.
    pub(crate) shadows: Vec<LampShadow>,
    /// Pixels of a side of each of their maps.
    pub(crate) shadow_side: u32,
    /// Whether [`crate::slots`] shares out the maps, which are drawn before.
    pub(crate) are_kept: bool,
}

impl LampTiles {
    /// When there are too many, the furthest from `eye` do not light. Without `matrix`, which goes
    /// from the scene to the picture, every lamp is in every tile. `kept` has the shadows of each one
    /// when they are shared out before, and `flat` says where the flat ones are.
    pub(crate) fn new(
        placed: &[PlacedLamp],
        kept: Option<&[Option<LampShadow>]>,
        flat: &[f32],
        matrix: Option<Mat4>,
        eye: Vec3,
        (width, height): (u32, u32),
    ) -> Self {
        let size = (width.div_ceil(TILE).max(1), height.div_ceil(TILE).max(1));
        let area = |it: &PlacedLamp| match matrix {
            Some(matrix) => area_of(it, matrix, (width, height)),
            None => Some([0, 0, u32::MAX, u32::MAX]),
        };
        let shadow = |index| kept.and_then(|kept| *kept.get(index)?);
        let flat = |index| flat.get(index).copied().unwrap_or_default();
        let seen = |(index, it): (usize, &PlacedLamp)| {
            Some((area(it)?, it.clone(), (shadow(index), flat(index))))
        };
        let mut lamps: Vec<_> = placed.iter().enumerate().filter_map(seen).collect();
        lamps.sort_by(|(_, a, _), (_, b, _)| reach_from(a, eye).total_cmp(&reach_from(b, eye)));
        lamps.truncate(MAX_LAMPS);

        let (columns, rows) = size;
        let mut tiles = Vec::new();
        for (row, column) in (0..rows).flat_map(|row| (0..columns).map(move |it| (row, it))) {
            let reaches = |([left, top, right, bottom], ..): &(Area, _, _)| {
                (*left..=*right).contains(&column) && (*top..=*bottom).contains(&row)
            };
            let bits = lamps.iter().rev().fold(0_u128, |bits, lamp| {
                bits.wrapping_shl(1) | u128::from(u8::from(reaches(lamp)))
            });
            tiles.extend(bits.to_le_bytes());
        }
        let shadow_side = side_of(placed.iter().filter(|it| it.lamp.shadows).count());
        let mut shadows = Vec::new();
        let mut numbers = Vec::new();
        for (_, placed, (shadow, flat)) in &lamps {
            let asks = kept.is_none() && placed.lamp.shadows && shadows.len() < MAX_SHADOWS;
            let new = asks.then(|| LampShadow::new(placed, shadows.len(), shadow_side));
            let shadow = shadow.or(new);
            numbers.extend(lamp_numbers(placed, shadow, *flat));
            shadows.extend(shadow);
        }
        numbers.resize(MAX_LAMPS.saturating_mul(LAMP_NUMBERS), 0.0);
        let lamps = to_bytes(&numbers);
        Self { lamps, size, tiles, shadows, shadow_side, are_kept: kept.is_some() }
    }
}

/// First and last tiles, left, top, right and bottom.
type Area = [u32; 4];

/// Numbers of each lamp for `light.wgsl`.
pub(crate) const LAMP_NUMBERS: usize = 16;

/// A lamp as `light.wgsl` reads it. `flat` is 1 plus the row of its flat shadows, or 0.
pub(crate) fn lamp_numbers(
    placed: &PlacedLamp,
    shadow: Option<LampShadow>,
    flat: f32,
) -> [f32; LAMP_NUMBERS] {
    let [red, green, blue] = placed.lamp.color;
    let [x, y, z] = placed.item.position;
    let side = shadow.map_or(0.0, |it| it.side as f32);
    let [across, up, deep, first] = shadow.map_or([0.0; 4], |it| it.numbers);
    let Lamp { reach, softness, .. } = placed.lamp;
    [
        x,
        y,
        z,
        reach,
        red,
        green,
        blue,
        side,
        across,
        up,
        deep,
        first,
        flat,
        softness / 2.0,
        placed.width() / 2.0,
        0.0,
    ]
}

/// How far a place is from where a lamp ends; less than 0 inside.
pub(crate) fn reach_from(placed: &PlacedLamp, eye: Vec3) -> f32 {
    Vec3::from(placed.item.position).distance(eye) - placed.lamp.reach
}

/// The tiles that a lamp may reach, if it is seen: those of the box around it.
fn area_of(
    PlacedLamp { item, lamp }: &PlacedLamp,
    matrix: Mat4,
    (width, height): (u32, u32),
) -> Option<Area> {
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let mut is_around_the_camera = false;
    for index in 0..8_u8 {
        let side = |bit: u8| if index & bit == 0 { -lamp.reach } else { lamp.reach };
        let corner = Vec3::from(item.position) + Vec3::new(side(1), side(2), side(4));
        let clip = matrix.mul_vec4(corner.extend(1.0));
        is_around_the_camera |= clip.w <= 0.0;
        (low, high) = (low.min(clip.xyz() / clip.w), high.max(clip.xyz() / clip.w));
    }
    if is_around_the_camera {
        (low, high) = (Vec3::NEG_ONE, Vec3::ONE);
    }
    if low.x > 1.0 || low.y > 1.0 || low.z > 1.0 || high.x < -1.0 || high.y < -1.0 || high.z < 0.0 {
        return None;
    }
    // Conversions stay within the range of the number, so what is outside goes to the edge.
    let tile = |part: f32, pixels: u32| ((part * 0.5 + 0.5) * pixels as f32) as u32 / TILE;
    Some([tile(low.x, width), tile(-high.y, height), tile(high.x, width), tile(-low.y, height)])
}

#[cfg(test)]
mod tests {
    use forja_schema::{Camera, Projection, Shape};

    use super::*;
    use crate::Item;
    use crate::frame::view_projection;

    fn lamp(position: [f32; 3], reach: f32) -> PlacedLamp {
        let rotation = [0.0, 0.0, 0.0, 1.0];
        let (shape, size, color) = (Shape::Box, [0.0; 3], [1.0; 3]);
        let item = Item { id: 0, shape, position, rotation, size, color };
        PlacedLamp { lamp: Lamp { color, reach, ..Lamp::default() }, item }
    }

    /// The lamps of each tile of a picture of 128 x 64 pixels that shows 4 x 2 metres.
    fn tiles(lamps: &[PlacedLamp]) -> Vec<u128> {
        let projection = Projection::Orthographic { height: 2.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let matrix = view_projection(&camera, 2.0);
        let found =
            LampTiles::new(lamps, None, &[], Some(matrix), Vec3::new(0.0, 0.0, 5.0), (128, 64));
        assert_eq!(found.size, (4, 2));
        let tile = |bytes: &[u8]| u128::from_le_bytes(bytes.try_into().unwrap());
        found.tiles.chunks(16).map(tile).collect()
    }

    #[test]
    fn each_tile_has_the_lamps_that_reach_it() {
        // One in the top left tile and one that reaches the right half.
        let lamps = [lamp([-1.5, 0.5, 0.0], 0.4), lamp([1.5, 0.0, 1.0], 1.4)];
        assert_eq!(tiles(&lamps), [2, 0, 1, 1, 0, 0, 1, 1], "the nearest is the first");
        let outside = [lamp([5.0, 0.0, 0.0], 1.0), lamp([0.0, 0.0, 9.0], 1.0)];
        assert_eq!(tiles(&outside), [0; 8]);
        assert_eq!(tiles(&[lamp([0.0, 0.0, 5.0], 50.0)]), [1; 8]);
    }

    #[test]
    fn only_the_nearest_lamps_light_when_there_are_too_many() {
        let lamps: Vec<_> = (0..200_u8).map(|it| lamp([0.0, 0.0, -f32::from(it)], 3.0)).collect();
        assert_eq!(tiles(&lamps), [u128::MAX; 8]);
    }
}
