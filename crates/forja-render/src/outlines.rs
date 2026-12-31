//! Where the opaque part of each drawing of a sheet ends, for what stops light in a flat level.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use forja_schema::Sheet;
use glam::Vec2;

use crate::SheetArt;

/// How far an edge may be from the pixels that it follows, in pixels. It joins the steps of a slope
/// of one pixel and keeps everything larger.
const TOLERANCE: f32 = 0.75;
/// Most edges of a drawing. One with more is followed with larger pixels.
const MAX_EDGES: usize = 2_048;
const BITS: usize = 8;

/// The opaque pixels of a sheet, and the edges of the cells that were asked for.
pub(crate) struct Outlines {
    pub(crate) sheet: Sheet,
    /// A bit for each pixel, row by row.
    opaque: Vec<u8>,
    width: usize,
    tolerance: f32,
    cells: RefCell<BTreeMap<u32, Arc<Outline>>>,
}

/// The edges of a cell.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Outline {
    /// From corner to corner, as shares of the cell to the right and down. What is opaque is at the
    /// right hand of who walks them.
    pub(crate) edges: Vec<[Vec2; 2]>,
    /// Whether every pixel is opaque along the top, the right, the bottom and the left.
    pub(crate) is_closed: [bool; 4],
}

/// The pixels of a cell.
struct Pixels {
    width: usize,
    height: usize,
    are_opaque: Vec<bool>,
}

impl Outlines {
    pub(crate) fn new(SheetArt { sheet, image, .. }: &SheetArt) -> Self {
        let (pixels, _) = image.rgba.as_chunks::<4>();
        let opaque = pixels.chunks(BITS).map(|pixels| {
            // As opaque as what `sprite.wgsl` draws.
            let bits = pixels.iter().rev();
            bits.fold(0_u8, |bits, [.., alpha]| bits.wrapping_shl(1) | alpha.wrapping_shr(7))
        });
        Self {
            sheet: sheet.clone(),
            opaque: opaque.collect(),
            width: image.width as usize,
            tolerance: TOLERANCE,
            cells: RefCell::default(),
        }
    }

    /// For what is seen from its side, where pixel art keeps each of its steps.
    pub(crate) fn for_bodies(art: &SheetArt) -> Self {
        let tolerance = if art.sheet.smooth { TOLERANCE } else { 0.0 };
        Self { tolerance, ..Self::new(art) }
    }

    pub(crate) fn of_cell(&self, cell: u32) -> Arc<Outline> {
        let mut cells = self.cells.borrow_mut();
        cells
            .entry(cell)
            .or_insert_with(|| Arc::new(self.pixels_of(cell).outline(self.tolerance)))
            .clone()
    }

    fn pixels_of(&self, cell: u32) -> Pixels {
        let [width, height] = self.sheet.cell.map(|side| side as usize);
        let columns = self.width.checked_div(width).unwrap_or_default().max(1);
        let cell = cell as usize;
        let left = cell.checked_rem(columns).unwrap_or_default().saturating_mul(width);
        let top = cell.checked_div(columns).unwrap_or_default().saturating_mul(height);
        let is_opaque = |x: usize, y: usize| {
            let row = top.saturating_add(y).saturating_mul(self.width);
            let place = row.saturating_add(left).saturating_add(x);
            let bits = self.opaque.get(place / BITS).copied().unwrap_or_default();
            bits & 1_u8.wrapping_shl((place % BITS) as u32) != 0
        };
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        Pixels { width, height, are_opaque: places.map(|(x, y)| is_opaque(x, y)).collect() }
    }
}

impl Pixels {
    /// Nothing outside of the cell is opaque.
    fn is_opaque(&self, x: Option<usize>, y: Option<usize>) -> bool {
        let (Some(x), Some(y)) = (x, y) else { return false };
        let place = y.saturating_mul(self.width).saturating_add(x);
        x < self.width && self.are_opaque.get(place).copied().unwrap_or_default()
    }

    fn outline(&self, tolerance: f32) -> Outline {
        let (right, bottom) = (self.width.checked_sub(1), self.height.checked_sub(1));
        let row = |y| (0..self.width).all(|x| self.is_opaque(Some(x), y));
        let column = |x| (0..self.height).all(|y| self.is_opaque(x, Some(y)));
        let is_closed = [row(Some(0)), column(right), row(bottom), column(Some(0))];
        let mut edges = self.edges(tolerance);
        let mut coarse = self.half();
        while edges.len() > MAX_EDGES && coarse.width.max(coarse.height) > 1 {
            edges = coarse.edges(tolerance);
            coarse = coarse.half();
        }
        Outline { edges, is_closed }
    }

    /// The same with half the pixels across and down, opaque where half of them were.
    fn half(&self) -> Self {
        let (width, height) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let is_opaque = |x: usize, y: usize| {
            let (x, y) = (x.saturating_mul(2), y.saturating_mul(2));
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)];
            let opaque = four.iter().filter(|(right, down)| {
                self.is_opaque(x.checked_add(*right), y.checked_add(*down))
            });
            opaque.count() >= 2
        };
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        Self { width, height, are_opaque: places.map(|(x, y)| is_opaque(x, y)).collect() }
    }

    fn edges(&self, tolerance: f32) -> Vec<[Vec2; 2]> {
        let size = Vec2::new(self.width as f32, self.height as f32);
        let mut edges = Vec::new();
        for corners in self.loops() {
            let corners = simple(&corners, tolerance);
            let next = corners.iter().cycle().skip(1);
            edges.extend(corners.iter().zip(next).map(|(a, b)| [*a / size, *b / size]));
        }
        edges
    }

    /// The corners of each line around opaque pixels, in order.
    fn loops(&self) -> Vec<Vec<Vec2>> {
        let row = self.width.saturating_add(1);
        // The sides that start at each corner of a pixel: to the right, down, to the left and up.
        let mut sides = vec![0_u8; row.saturating_mul(self.height.saturating_add(1))];
        let mut start = |x: usize, y: usize, way: u8| {
            if let Some(side) = sides.get_mut(y.saturating_mul(row).saturating_add(x)) {
                *side |= 1_u8.wrapping_shl(way.into());
            }
        };
        for (y, x) in (0..self.height).flat_map(|y| (0..self.width).map(move |x| (y, x))) {
            if !self.is_opaque(Some(x), Some(y)) {
                continue;
            }
            let (right, down) = (x.saturating_add(1), y.saturating_add(1));
            if !self.is_opaque(Some(x), y.checked_sub(1)) {
                start(x, y, 0);
            }
            if !self.is_opaque(Some(right), Some(y)) {
                start(right, y, 1);
            }
            if !self.is_opaque(Some(x), Some(down)) {
                start(right, down, 2);
            }
            if !self.is_opaque(x.checked_sub(1), Some(y)) {
                start(x, down, 3);
            }
        }
        let mut loops = Vec::new();
        for first in 0..sides.len() {
            // The first corner of a line is its highest one, so the line turns there.
            while sides.get(first).is_some_and(|it| *it != 0) {
                loops.push(follow(&mut sides, row, first));
            }
        }
        loops
    }
}

/// Takes out of `sides` the line that goes through a place, and returns where it turns.
fn follow(sides: &mut [u8], row: usize, first: usize) -> Vec<Vec2> {
    let mut corners = Vec::new();
    // It goes on through the side that is there. Around a hole the first one goes down.
    let side = sides.get(first).copied().unwrap_or_default();
    let (mut place, mut way) = (first, side.trailing_zeros().try_into().unwrap_or(0_u8));
    while let Some(side) = sides.get_mut(place) {
        // To the right first, so that two pixels that only touch at a corner are two things.
        let turns = [1, 0, 3].map(|turn: u8| way.wrapping_add(turn) % 4);
        let Some(next) = turns.into_iter().find(|it| *side & 1_u8.wrapping_shl((*it).into()) != 0)
        else {
            break;
        };
        *side &= !1_u8.wrapping_shl(next.into());
        if next != way || corners.is_empty() {
            let (x, y) = (place.checked_rem(row), place.checked_div(row));
            corners.push(Vec2::new(x.unwrap_or(0) as f32, y.unwrap_or(0) as f32));
        }
        way = next;
        place = match way {
            0 => place.saturating_add(1),
            1 => place.saturating_add(row),
            2 => place.saturating_sub(1),
            _ => place.saturating_sub(row),
        };
    }
    corners
}

/// The corners that matter of a closed line, as Douglas and Peucker choose them.
fn simple(corners: &[Vec2], tolerance: f32) -> Vec<Vec2> {
    let far = |a: &Vec2, b: &Vec2| {
        let first = corners.first().copied().unwrap_or_default();
        a.distance_squared(first).total_cmp(&b.distance_squared(first))
    };
    let furthest = (0..).zip(corners).max_by(|(_, a), (_, b)| far(a, b));
    let (Some((middle, _)), true) = (furthest, corners.len() > 4) else { return corners.to_vec() };
    let end = corners.len();
    let at = |place: usize| corners.get(place.checked_rem(end).unwrap_or(0)).copied();
    let mut kept = vec![false; end];
    let mut parts = vec![(0, middle), (middle, end)];
    while let Some((from, to)) = parts.pop() {
        if let Some(kept) = kept.get_mut(from) {
            *kept = true;
        }
        let (Some(a), Some(b)) = (at(from), at(to)) else { continue };
        let away =
            (from.saturating_add(1)..to).filter_map(|it| Some((it, distance(at(it)?, a, b))));
        let furthest = away.max_by(|(_, a), (_, b)| a.total_cmp(b));
        if let Some((place, _)) = furthest.filter(|(_, away)| *away > tolerance) {
            parts.extend([(from, place), (place, to)]);
        }
    }
    corners.iter().zip(kept).filter(|(_, kept)| *kept).map(|(corner, _)| *corner).collect()
}

/// From a point to the line between two others.
fn distance(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let share = ((point - a).dot(along) / along.length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
    point.distance(a + along * share)
}

#[cfg(test)]
mod tests {
    use forja_assets::Texture;

    use super::*;

    fn outline(rows: &[&str]) -> Outline {
        let are_opaque = rows.iter().flat_map(|row| row.chars().map(|it| it == '#')).collect();
        Pixels { width: rows[0].len(), height: rows.len(), are_opaque }.outline(TOLERANCE)
    }

    /// How much of the cell is inside, which only is right if every line is closed and goes around
    /// what is opaque in the same way.
    fn area(outline: &Outline) -> f32 {
        outline.edges.iter().map(|[a, b]| a.perp_dot(*b) / 2.0).sum()
    }

    #[test]
    fn a_full_cell_has_four_edges() {
        let found = outline(&["##", "##"]);
        assert_eq!(found.is_closed, [true; 4]);
        let corners = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        assert_eq!(found.edges, [0, 1, 2, 3].map(|it| [corners[it], corners[(it + 1) % 4]]));
        assert_eq!(outline(&["..", ".."]), Outline::default());
    }

    #[test]
    fn the_edges_follow_holes_corners_that_touch_and_slopes() {
        let ring = outline(&["####", "#..#", "#..#", "####"]);
        assert_eq!((ring.edges.len(), area(&ring)), (8, 0.75));
        let touching = outline(&["##..", "##..", "..##", "..##"]);
        assert_eq!((touching.edges.len(), area(&touching)), (8, 0.5));
        assert_eq!(touching.is_closed, [false; 4]);
        let slope = outline(&["#.....", "##....", "###...", "####..", "#####.", "######"]);
        assert!(slope.edges.len() <= 5, "{:?}", slope.edges);
        assert!((area(&slope) - 0.55).abs() < 0.06, "{}", area(&slope));
        assert_eq!(slope.is_closed, [false, false, true, true]);
    }

    #[test]
    fn a_drawing_like_noise_has_few_edges_and_does_not_take_long() {
        let side = 512;
        let are_opaque = (0..side * side).map(|it| (it / side + it) % 2 == 0).collect();
        let noise = Pixels { width: side, height: side, are_opaque }.outline(TOLERANCE);
        assert!((1..=MAX_EDGES).contains(&noise.edges.len()), "{}", noise.edges.len());
    }

    #[test]
    fn each_cell_of_a_sheet_has_its_own_edges() {
        // Two cells of 3 x 1 pixels in each of two rows.
        let opaque = [[0, 1, 1, 1, 1, 1], [0, 0, 0, 1, 0, 0]].concat();
        let rgba = opaque.iter().flat_map(|it| [9, 9, 9, if *it == 1 { 128 } else { 127 }]);
        let image = Texture { width: 6, height: 2, rgba: rgba.collect() };
        let sheet = Sheet {
            image: String::new(),
            relief: None,
            smooth: false,
            thick: false,
            volume: 0.0,
            lit: false,
            cell: [3, 1],
            animations: BTreeMap::new(),
        };
        let outlines = Outlines::new(&SheetArt { sheet, image, relief: None });
        let areas = [0, 1, 2, 3].map(|cell| (area(&outlines.of_cell(cell)) * 3.0).round());
        assert_eq!(areas, [2.0, 3.0, 0.0, 1.0]);
    }
}
