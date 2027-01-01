//! How a material of the game that moves corners divides a shape into squares.

use std::cell::RefCell;
use std::collections::BTreeMap;

use forja_schema::{MaterialCorners, Shape};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::Item;

const VERTICES_PER_SQUARE: u32 = 6;
/// The corners of a square, as in `shape.wgsl`.
const PATCH: [(u32, u32); 6] = [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)];
/// Bands and slices of a round shape that does not bend, as in `shape.wgsl`.
const BANDS: u32 = 13;
const SLICES: u32 = 24;
/// Share of a square between a corner and the places that say where its surface looks.
const BESIDE: f32 = 0.125;
/// From how many metres on a camera does not bring the corners closer.
const NEAREST: f32 = 0.25;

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
pub fn rounds(cells: u32) -> (u32, u32) {
    ((cells | 1).max(BANDS), cells.saturating_mul(2).max(SLICES))
}

/// Squares along each side of a box as large as `item`, which are about as wide as high, and metres
/// to the places beside each corner.
pub fn cells_of(corners: Option<&MaterialCorners>, item: &Item) -> [f32; 4] {
    let cells = corners.map_or(1, |it| it.cells).max(1) as f32;
    let longest = item.size.into_iter().fold(0.001, f32::max);
    let [x, y, z] = item.size.map(|side| (side / longest * cells).ceil().clamp(1.0, cells));
    [x, y, z, longest / cells * BESIDE]
}

/// Where the corners of `item` are closest along each side, from -1 to 1; metres between those that are
/// evenly apart; how much faster they get apart along each side; and nothing. `eye` is as in `view.wgsl`.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
pub fn near_of(corners: Option<&MaterialCorners>, item: &Item, eye: [f32; 4]) -> [f32; 8] {
    let longest = item.size.into_iter().fold(0.001, f32::max);
    let apart = longest / corners.map_or(1, |it| it.cells).max(1) as f32;
    let even = [0.0, 0.0, 0.0, apart, 0.0, 0.0, 0.0, 0.0];
    let [x, y, z, from_a_place] = eye;
    // Without perspective nothing is near.
    let follows = corners.is_some_and(|it| it.near_camera) && from_a_place > 0.0;
    if !follows || item.shape != Shape::Box {
        return even;
    }
    let half = Vec3::from(item.size).max(Vec3::splat(0.001)) / 2.0;
    let away = Vec3::new(x, y, z) - Vec3::from(item.position);
    let own = Quat::from_array(item.rotation).inverse() * away;
    let nearest = own.clamp(-half, half);
    let near = nearest / half;
    // So that each square looks as wide as the next one, whatever its distance.
    let spread = (half + nearest.abs()) / own.distance(nearest).max(NEAREST);
    let spread = spread.to_array().map(f32::asinh);
    let ([x, y, z], [along_x, along_y, along_z]) = (near.to_array(), spread);
    [x, y, z, apart, along_x, along_y, along_z, 0.0]
}

/// Columns and rows of squares of each side of a shape that bends, in the order of `coat.wgsl`.
fn sides_of(corners: &MaterialCorners, item: &Item) -> Vec<(u32, u32)> {
    if item.shape == Shape::Box {
        let [x, y, z, _] = cells_of(Some(corners), item).map(|it| it as u32);
        return [(x, y), (z, x), (y, z)].into_iter().flat_map(|it| [it; 2]).collect();
    }
    let (bands, slices) = rounds(corners.cells);
    vec![(slices, bands)]
}

/// The vertices of a shape that bends.
pub(crate) fn vertices_of(corners: &MaterialCorners, item: &Item) -> u32 {
    let squares = sides_of(corners, item).into_iter().map(|(a, b)| a.saturating_mul(b));
    squares.fold(0, u32::saturating_add).saturating_mul(VERTICES_PER_SQUARE)
}

/// The order to draw the vertices of shapes that bend, one buffer for each division in squares. The
/// squares around a corner share its number, so the graphics card moves it once instead of six times.
#[derive(Default)]
pub(crate) struct Orders(RefCell<[Known; 2]>);

/// Those of this picture and those of the last one, by the sides that they are for.
type Known = BTreeMap<Vec<(u32, u32)>, wgpu::Buffer>;

impl Orders {
    /// Forgets what the last picture did not use. To call before each picture.
    pub(crate) fn begin(&self) {
        let mut known = self.0.borrow_mut();
        let [now, last] = &mut *known;
        *last = std::mem::take(now);
    }

    pub(crate) fn of(
        &self,
        device: &wgpu::Device,
        corners: &MaterialCorners,
        item: &Item,
    ) -> wgpu::Buffer {
        let sides = sides_of(corners, item);
        let mut known = self.0.borrow_mut();
        let [now, last] = &mut *known;
        let create = || {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("corners"),
                contents: &order_of(&sides),
                usage: wgpu::BufferUsages::INDEX,
            })
        };
        let order = now.get(&sides).or_else(|| last.get(&sides)).cloned();
        let order = order.unwrap_or_else(create);
        now.insert(sides, order.clone());
        order
    }
}

/// The numbers of the vertices that `coat.wgsl` would draw one after the other, but with the same
/// one for the same corner of a side.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "`check_work` keeps the vertices far below the limit"
)]
fn order_of(sides: &[(u32, u32)]) -> Vec<u8> {
    let mut order = Vec::new();
    let mut first = 0_u32;
    for (columns, rows) in sides {
        let number = |x: u32, y: u32| {
            // The last corners have no square of their own.
            let (column, row) = (x.min(columns - 1), y.min(rows - 1));
            // The first of `PATCH` that is there.
            let corner = match (x > column, y > row) {
                (false, false) => 0,
                (true, false) => 1,
                (true, true) => 2,
                (false, true) => 5,
            };
            first + (row * columns + column) * VERTICES_PER_SQUARE + corner
        };
        for (y, x) in (0..*rows).flat_map(|y| (0..*columns).map(move |x| (y, x))) {
            let numbers = PATCH.map(|(right, up)| number(x + right, y + up));
            order.extend(numbers.into_iter().flat_map(u32::to_le_bytes));
        }
        first += columns * rows * VERTICES_PER_SQUARE;
    }
    order
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn each_corner_of_a_side_is_moved_once_and_stays_in_its_place() {
        // The side, column and row of a vertex, as `coat.wgsl` finds them.
        let sides = [(3, 2), (3, 2), (1, 4)];
        let corner_of = |vertex: u32| {
            let mut square = vertex / VERTICES_PER_SQUARE;
            let mut side = 0;
            while square >= sides[side].0 * sides[side].1 {
                square -= sides[side].0 * sides[side].1;
                side += 1;
            }
            let (right, up) = PATCH[(vertex % VERTICES_PER_SQUARE) as usize];
            (side, square % sides[side].0 + right, square / sides[side].0 + up)
        };
        let order = order_of(&sides);
        let order: Vec<_> = order.as_chunks().0.iter().map(|it| u32::from_le_bytes(*it)).collect();
        assert_eq!(order.len(), 16 * 6);
        for (vertex, number) in (0..).zip(&order) {
            assert_eq!(corner_of(vertex), corner_of(*number));
        }
        let moved: BTreeSet<_> = order.into_iter().collect();
        assert_eq!(moved.len(), 12 + 12 + 10);
    }
}
