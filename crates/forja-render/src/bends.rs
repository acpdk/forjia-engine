use forja_schema::{MaterialCorners, Shape};

use crate::Item;

const VERTICES_PER_SQUARE: u32 = 6;
/// Bands and slices of a round shape that does not bend, as in `shape.wgsl`.
const BANDS: u32 = 13;
const SLICES: u32 = 24;
/// Share of a square between a corner and the places that say where its surface looks.
const BESIDE: f32 = 0.125;

/// What `at.wgsl` asks about how a material bends things.
pub(crate) fn declare(corners: Option<&MaterialCorners>) -> String {
    let (bands, slices) = rounds(corners.map_or(1, |it| it.cells));
    let (moved, reach) = corners.map_or(("at.own", 0.0), |it| ("corner(at)", it.reach));
    format!(
        "const BENDS = {};\n\
         const REACH = {reach:?}f;\n\
         const FINE_BANDS = {bands}u;\n\
         const FINE_SLICES = {slices}u;\n\
         fn moved_corner(at: At) -> vec3f {{\n    return {moved};\n}}\n",
        corners.is_some()
    )
}

/// Bands, always odd because the middle one is the straight side of a capsule, and slices.
fn rounds(cells: u32) -> (u32, u32) {
    ((cells | 1).max(BANDS), cells.saturating_mul(2).max(SLICES))
}

/// Squares along each side of a box as large as `item`, which are about as wide as high, and metres
/// to the places beside each corner.
pub(crate) fn cells_of(corners: Option<&MaterialCorners>, item: &Item) -> [f32; 4] {
    let cells = corners.map_or(1, |it| it.cells).max(1) as f32;
    let longest = item.size.into_iter().fold(0.001, f32::max);
    let [x, y, z] = item.size.map(|side| (side / longest * cells).ceil().clamp(1.0, cells));
    [x, y, z, longest / cells * BESIDE]
}

/// The vertices of a shape that bends.
pub(crate) fn vertices_of(corners: &MaterialCorners, item: &Item) -> u32 {
    let squares = if item.shape == Shape::Box {
        let [x, y, z, _] = cells_of(Some(corners), item).map(|it| it as u32);
        let sides = [(x, y), (z, x), (y, z)].map(|(a, b)| a.saturating_mul(b));
        sides.into_iter().fold(0, u32::saturating_add).saturating_mul(2)
    } else {
        let (bands, slices) = rounds(corners.cells);
        bands.saturating_mul(slices)
    };
    squares.saturating_mul(VERTICES_PER_SQUARE)
}
