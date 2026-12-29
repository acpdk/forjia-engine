//! Which lamps reach each part of what the camera sees, for `many.wgsl`.

use glam::{Mat4, Vec3};

use forja_schema::{FAR_METRES, NEAR_METRES};

use crate::PlacedLamp;
use crate::frame::to_bytes;
use crate::lamps::{LAMP_NUMBERS, lamp_numbers, reach_from};
use crate::slots::KeptLamps;

/// Most lamps of one picture.
const MAX_LAMPS: usize = 512;
/// Most lamps of one cell.
const MAX_IN_CELL: usize = 64;
/// Lamps that each pixel looks at, as in `many.wgsl`.
const LOOKED: usize = 16;
/// Cells across, down and away from the camera, as in `many.wgsl`.
const COLUMNS: usize = 16;
const ROWS: usize = 9;
const SLICES: usize = 24;
/// Closer to a lamp than this, all places count the same, in metres.
const NEAREST: f32 = 0.3;

/// What `many.wgsl` reads.
pub(crate) struct ManyLamps {
    pub(crate) lamps: Vec<u8>,
    pub(crate) cells: Vec<u8>,
}

/// From where the lamps are seen.
pub(crate) struct Grid {
    /// From the scene to the picture.
    pub(crate) matrix: Mat4,
    pub(crate) eye: Vec3,
    /// Whether things look smaller with distance.
    pub(crate) is_deep: bool,
}

/// A lamp as the camera sees it: to the right, up and away from it, in metres.
struct Seen {
    place: Vec3,
    reach: f32,
    bright: f32,
}

/// Part of the cells along one side, from one metre to another.
type Span = (f32, f32);

impl ManyLamps {
    /// Takes the place of the lamps when they are not many.
    pub(crate) fn none() -> Self {
        // One lamp and one place in the list, because a buffer cannot be empty.
        Self { lamps: to_bytes(&[0.0; LAMP_NUMBERS]), cells: cell_bytes((0.0, 0.0), [0, 0], &[]) }
    }

    /// When there are too many, the furthest do not light. `flat` says where the
    /// flat shadows of each one are, and `picture` counts those that are joined.
    pub(crate) fn new(kept: &KeptLamps, flat: &[f32], grid: &Grid, picture: u32) -> Self {
        let away = |it: &PlacedLamp| reach_from(it, grid.eye);
        let flat = flat.iter().copied().chain(std::iter::repeat(0.0));
        let mut lamps: Vec<_> = kept.lamps.iter().zip(&kept.shadows).zip(flat).collect();
        lamps.sort_by(|((a, _), _), ((b, _), _)| away(a).total_cmp(&away(b)));
        lamps.truncate(MAX_LAMPS);

        let seen: Vec<Seen> = lamps.iter().map(|((placed, _), _)| grid.see(placed)).collect();
        let nearest = seen.iter().map(|it| it.place.z - it.reach).fold(FAR_METRES, f32::min);
        let furthest = seen.iter().map(|it| it.place.z + it.reach).fold(NEAR_METRES, f32::max);
        let span = (nearest.max(NEAR_METRES), furthest.min(FAR_METRES));
        if span.0 >= span.1 {
            return Self { cells: cell_bytes((0.0, 1.0), [picture, 1], &[]), ..Self::none() };
        }
        let mut cells = vec![Vec::new(); COLUMNS.saturating_mul(ROWS).saturating_mul(SLICES)];
        for (index, lamp) in (0..).zip(&seen) {
            grid.spread(index, lamp, span, &mut cells);
        }
        let numbers = lamps.iter();
        let numbers =
            numbers.flat_map(|((lamp, shadow), flat)| lamp_numbers(lamp, **shadow, *flat));
        Self {
            lamps: to_bytes(&numbers.collect::<Vec<_>>()),
            cells: cell_bytes(span, [picture, 1], &cells),
        }
    }
}

impl Grid {
    /// Metres from the middle of the picture to its right and top edges, one metre away with
    /// perspective.
    fn edges(&self) -> (f32, f32) {
        let size = |row| self.matrix.row(row).truncate().length().recip();
        (size(0), size(1))
    }

    fn see(&self, PlacedLamp { item, lamp }: &PlacedLamp) -> Seen {
        let clip = self.matrix.mul_vec4(Vec3::from(item.position).extend(1.0));
        let (right, top) = self.edges();
        let away =
            if self.is_deep { clip.w } else { NEAR_METRES + clip.z * (FAR_METRES - NEAR_METRES) };
        Seen {
            place: Vec3::new(clip.x * right, clip.y * top, away),
            reach: lamp.reach,
            bright: Vec3::from(lamp.color).dot(Vec3::new(0.3, 0.5, 0.2)),
        }
    }

    /// Adds a lamp to the cells that it reaches, with its light there.
    fn spread(&self, index: u32, lamp: &Seen, (start, end): Span, cells: &mut [Vec<(f32, u32)>]) {
        let (right, top) = self.edges();
        let most = lamp.reach * lamp.reach;
        let deep = |slice: usize| {
            let part = slice as f32 / SLICES as f32;
            start + (end - start) * part * part
        };
        let layers = cells.chunks_mut(COLUMNS.saturating_mul(ROWS)).enumerate();
        for (slice, layer) in layers {
            let span = (deep(slice), deep(slice.saturating_add(1)));
            let ahead = square_to(lamp.place.z, span);
            if ahead >= most {
                continue;
            }
            // The first goes from left to right, and the second from top to bottom.
            let across: [f32; COLUMNS] = std::array::from_fn(|column| {
                square_to(lamp.place.x, self.side_of(column, COLUMNS, right, span))
            });
            let down: [f32; ROWS] = std::array::from_fn(|row| {
                square_to(-lamp.place.y, self.side_of(row, ROWS, top, span))
            });
            for (row, down) in layer.chunks_mut(COLUMNS).zip(down) {
                for (cell, across) in row.iter_mut().zip(across) {
                    let square = ahead + down + across;
                    if square < most {
                        let part = square / most;
                        let end = 1.0 - part * part;
                        let light = lamp.bright * end * end / square.max(NEAREST * NEAREST);
                        cell.push((light, index));
                    }
                }
            }
        }
    }

    /// From where to where a cell goes along a side of `count` cells. `edge` is half of it.
    fn side_of(&self, cell: usize, count: usize, edge: f32, (near, far): Span) -> Span {
        let part = |cell: usize| (cell as f32 / count as f32 * 2.0 - 1.0) * edge;
        let (low, high) = (part(cell), part(cell.saturating_add(1)));
        if !self.is_deep {
            return (low, high);
        }
        ((low * near).min(low * far), (high * near).max(high * far))
    }
}

/// The square of the distance from a place to a part of its line.
fn square_to(place: f32, (low, high): Span) -> f32 {
    let away = place - place.clamp(low, high);
    away * away
}

/// The `Cells` of the shader. `lamps` has the light and the place of those of each cell.
fn cell_bytes((start, end): Span, numbers: [u32; 2], lamps: &[Vec<(f32, u32)>]) -> Vec<u8> {
    let mut bytes = to_bytes(&[start, end]);
    bytes.extend(numbers.into_iter().flat_map(u32::to_le_bytes));
    let mut list = Vec::new();
    for cell in 0..COLUMNS.saturating_mul(ROWS).saturating_mul(SLICES) {
        let mut found = lamps.get(cell).cloned().unwrap_or_default();
        if found.len() > LOOKED {
            // With the same light, the nearest to the camera goes first.
            found.sort_by(|(a, first), (b, second)| b.total_cmp(a).then(first.cmp(second)));
            found.truncate(MAX_IN_CELL);
        }
        let first = u32::try_from(list.len()).unwrap_or(0);
        let count = u32::try_from(found.len()).unwrap_or(0);
        bytes.extend((first << 8 | count).to_le_bytes());
        list.extend(found.into_iter().map(|(_, index)| index));
    }
    if list.is_empty() {
        list.push(0);
    }
    bytes.extend(list.into_iter().flat_map(u32::to_le_bytes));
    bytes
}
