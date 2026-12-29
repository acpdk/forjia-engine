//! Cuts a box, a ball or a capsule into pieces that together fill it.
//!
//! A [`Cut`] is a few numbers, and its pieces are computed from them. The rules, the physics and
//! the picture each compute the ones they need, so a game only keeps and compares the numbers.
//!
//! Each piece is what is nearer to one point than to the others: a Voronoi cell. It has flat sides
//! and no hollows, which is what physics need to be fast.

#![forbid(unsafe_code)]

mod cell;
mod parts;
mod recent;

use std::sync::Arc;

use forja_schema::{MAX_PIECES, MIN_SOLID_SIZE, Shape};
use forja_work::in_parallel;
use glam::Vec3;
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;
use serde::{Deserialize, Serialize};

pub use cell::{Cell, Face};
pub use parts::parts_of;

/// Points tried for each piece; the one farthest from the others is used, so that few pieces are thin.
const TRIES: usize = 6;
/// How much larger pieces are across the whole than where it was hit, about.
const FINER: f32 = 10.0;
/// Where the flat sides of a round shape are along each side of the cube that it is made from.
const ROUND_SIDES: [f32; 7] = [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0];
/// How far out those sides are, as a share of the radius. Below 1, so that their corners stick out
/// about as much as their middles sink.
const ROUND_REACH: f32 = 0.985;

/// Fewest pieces of a box that several cores cut together. Below it they take less than a quarter of a
/// millisecond, about twice what it takes to call the other cores.
const MANY: usize = 16;

/// How a shape is cut into pieces. The same numbers always give the same pieces.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    /// The shape before it broke.
    pub shape: Shape,
    /// Its full width, height and depth, in metres. The depth of a flat box is any: see
    /// [`Piece::scale`].
    pub size: Vec3,
    /// Whether every cut goes along z, for what only moves in x and y.
    pub is_flat: bool,
    /// How many pieces to make, up to [`MAX_PIECES`].
    pub pieces: u32,
    /// Changes where the cuts are.
    pub seed: u32,
    /// Where it was hit, measured from its centre before it turns. Pieces are smaller there. Without
    /// it they are alike everywhere.
    pub hit: Option<Vec3>,
}

/// One piece of something that broke.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    /// What it is a piece of.
    pub cut: Cut,
    /// Which one, from 0. It does not change when other pieces are removed.
    pub number: u32,
    /// Seconds until it is removed; without them it stays.
    pub seconds_left: Option<f32>,
}

impl Piece {
    /// How much larger or smaller than its cell it is drawn. It shrinks before it is removed, and a
    /// piece of a flat box is as deep as `depth`.
    pub fn scale(&self, depth: f32) -> Vec3 {
        /// Seconds that it takes.
        const SHRINKS: f32 = 0.5;
        let scale = self.seconds_left.map_or(1.0, |left| (left / SHRINKS).clamp(0.0, 1.0));
        let is_flat_box = self.cut.is_flat && self.cut.shape == Shape::Box;
        Vec3::new(1.0, 1.0, if is_flat_box { depth / self.cut.size.z } else { 1.0 }) * scale
    }
}

impl Cut {
    /// Every piece by its number, measured from the centre of the whole. Nothing in the place of one
    /// that is smaller than anything that collides.
    pub fn cells(&self) -> Vec<Option<Cell>> {
        let points = self.points();
        // Each one only depends on the points, so it is the same whoever cuts it.
        let cell = |own: &Vec3| self.around(*own, &points);
        if self.shape == Shape::Box && points.len() < MANY {
            return points.iter().map(cell).collect();
        }
        in_parallel(&points, cell)
    }

    /// The same as [`cells`](Self::cells). The rules, the physics and the picture ask for those of
    /// what has just broken one after another, and only the first one waits for them.
    pub fn shared_cells(&self) -> Arc<[Option<Cell>]> {
        recent::cells_of(self)
    }

    /// What is nearer to `own` than to the other points.
    fn around(&self, own: Vec3, points: &[Vec3]) -> Option<Cell> {
        let mut cell = Cell::cuboid(self.size, self.shape == Shape::Box);
        let mut others: Vec<_> = points.iter().map(|it| (own.distance(*it), *it)).collect();
        others.retain(|(_, other)| *other != own);
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (gap, other) in others {
            if gap / 2.0 > cell.farthest_from(own) {
                break;
            }
            let normal = (other - own) / gap;
            cell.cut(normal, normal.dot(own.midpoint(other)), false);
        }
        if self.shape != Shape::Box {
            for direction in round_directions() {
                cell.cut(direction, self.reach(direction), true);
            }
        }
        let [low, high] = cell.bounds()?;
        let sides = if self.is_flat { (high - low).with_z(0.0) } else { high - low };
        (sides.max_element() >= MIN_SOLID_SIZE && cell.middle().is_some()).then_some(cell)
    }

    /// The direction out of the whole at a corner of a piece, so that round shapes look round. At a
    /// cut, the one of the face.
    pub fn normal_at(&self, corner: Vec3, face: &Face) -> Vec3 {
        if self.shape == Shape::Box || !face.is_outside {
            return face.normal;
        }
        let half = self.straight_half();
        let axis = Vec3::new(0.0, corner.y.clamp(-half, half), 0.0);
        (corner - axis).normalize_or(face.normal)
    }

    /// Half the height of the straight side of a capsule.
    fn straight_half(&self) -> f32 {
        ((self.size.y - self.size.x) / 2.0).max(0.0)
    }

    /// How far the round shape goes in a direction.
    fn reach(&self, direction: Vec3) -> f32 {
        self.size.x / 2.0 * ROUND_REACH + self.straight_half() * direction.y.abs()
    }

    fn contains(&self, point: Vec3) -> bool {
        let half = self.straight_half();
        let axis = Vec3::new(0.0, point.y.clamp(-half, half), 0.0);
        self.shape == Shape::Box || point.distance(axis) < self.size.x / 2.0
    }

    /// The point of the shape nearest to another, more or less.
    fn nearest_inside(&self, point: Vec3) -> Vec3 {
        let point = point.clamp(-self.size / 2.0, self.size / 2.0);
        let point = if self.is_flat { point.with_z(0.0) } else { point };
        if self.contains(point) {
            return point;
        }
        let half = self.straight_half();
        let axis = Vec3::new(0.0, point.y.clamp(-half, half), 0.0);
        axis + (point - axis).clamp_length_max(self.size.x / 2.0)
    }

    /// The point of each piece.
    fn points(&self) -> Vec<Vec3> {
        let mut random = Pcg32::seed_from_u64(u64::from(self.seed));
        let mut points: Vec<Vec3> = Vec::new();
        let hit = self.hit.filter(|it| it.is_finite()).map(|it| self.nearest_inside(it));
        let finest = self.size.length() / FINER;
        for _ in 0..self.pieces.min(MAX_PIECES) {
            let mut best = (f32::NEG_INFINITY, Vec3::ZERO);
            for _ in 0..TRIES {
                let mut point = self.point_inside(&mut random);
                let mut needs = 1.0;
                if let Some(hit) = hit {
                    // Closer to the hit, points may be closer to each other.
                    point = hit + (point - hit) * share(&mut random);
                    needs = finest + hit.distance(point);
                }
                let gaps = points.iter().map(|it| it.distance_squared(point));
                let gap = gaps.fold(f32::INFINITY, f32::min) / (needs * needs);
                if gap > best.0 {
                    best = (gap, point);
                }
            }
            points.push(best.1);
        }
        points
    }

    fn point_inside(&self, random: &mut Pcg32) -> Vec3 {
        /// More than half of the box of a ball is inside it, so this many tries hardly ever fail.
        const TRIES: usize = 16;
        let mut point = Vec3::ZERO;
        for _ in 0..TRIES {
            point = Vec3::from([0; 3].map(|_| share(random) - 0.5)) * self.size;
            if self.is_flat {
                point.z = 0.0;
            }
            if self.contains(point) {
                break;
            }
        }
        point
    }
}

/// From 0 to almost 1.
fn share(random: &mut Pcg32) -> f32 {
    /// As many as a 32-bit float tells apart.
    const STEPS: u32 = 1 << 24;
    (random.next_u32() % STEPS) as f32 / STEPS as f32
}

/// Directions to every side, about as far from each other. They come from a cube because the sines
/// of the usual ball are not the same on every system.
fn round_directions() -> impl Iterator<Item = Vec3> {
    let all = ROUND_SIDES.into_iter().flat_map(|x| {
        ROUND_SIDES.into_iter().flat_map(move |y| ROUND_SIDES.map(|z| Vec3::new(x, y, z)))
    });
    let [first, ..] = ROUND_SIDES;
    all.filter(move |it| it.abs().max_element() == first.abs()).map(Vec3::normalize)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

    use super::*;

    fn cut(shape: Shape, size: [f32; 3], pieces: u32, seed: u32) -> Cut {
        Cut { shape, size: size.into(), is_flat: false, pieces, seed, hit: None }
    }

    fn cells(cut: &Cut) -> Vec<Cell> {
        cut.cells().into_iter().flatten().collect()
    }

    const SHAPES: [(Shape, [f32; 3]); 5] = [
        (Shape::Box, [1.0, 1.0, 1.0]),
        (Shape::Box, [4.0, 0.2, 0.3]),
        (Shape::Box, [2.0, 2.0, 0.01]),
        (Shape::Ball, [2.0, 2.0, 2.0]),
        (Shape::Capsule, [1.0, 3.0, 1.0]),
    ];

    #[test]
    fn the_pieces_fill_the_shape_once() {
        use std::f32::consts::PI;
        let volumes = [1.0, 0.24, 0.04, PI * 4.0 / 3.0, PI * (0.25 * 2.0 + 1.0 / 6.0)];
        for ((shape, size), volume) in SHAPES.into_iter().zip(volumes) {
            for seed in 0..8 {
                for hit in [None, Some(Vec3::from(size) / 2.0)] {
                    for is_flat in [false, true] {
                        let cut = Cut { hit, is_flat, ..cut(shape, size, 24, seed) };
                        let cells = cells(&cut);
                        let sum: f32 = cells.iter().map(Cell::volume).sum();
                        // The sides of a round shape are flat.
                        let error = if shape == Shape::Box { 1e-3 } else { 0.03 };
                        assert!((sum / volume - 1.0).abs() < error, "{cut:?}: {sum}, not {volume}");
                        assert!(cells.len() >= 20, "{cut:?}: {}", cells.len());
                    }
                }
            }
        }
    }

    #[test]
    fn every_piece_is_closed_and_has_no_hollows() {
        for (shape, size) in SHAPES {
            for seed in 0..20 {
                for cell in cells(&cut(shape, size, 24, seed)) {
                    let mut sides = Vec::new();
                    for face in &cell.faces {
                        let next = face.corners.iter().cycle().skip(1);
                        sides.extend(face.corners.iter().zip(next).map(|(a, b)| (*a, *b)));
                        for point in cell.points() {
                            let out = face.normal.dot(point - *face.corners.first().unwrap());
                            assert!(out < 1e-3, "{shape:?} {seed}: {out}");
                        }
                    }
                    for (a, b) in &sides {
                        let back = sides.iter().filter(|it| **it == (*b, *a)).count();
                        assert_eq!(back, 1, "{shape:?} {seed}: a side has another face behind");
                    }
                }
            }
        }
    }

    #[test]
    fn pieces_are_smaller_where_it_was_hit() {
        let whole = cut(Shape::Box, [2.0, 2.0, 0.05], 40, 0);
        let corner = Vec3::new(1.0, 1.0, 0.0);
        let near = |cut: &Cut| {
            let cells = cells(cut);
            cells.iter().filter(|it| it.middle().unwrap().distance(corner) < 0.7).count()
        };
        let sum = |hit| -> usize { (0..10).map(|seed| near(&Cut { seed, hit, ..whole })).sum() };
        assert!(sum(Some(corner)) > sum(None) * 2, "{} {}", sum(Some(corner)), sum(None));
    }

    #[test]
    fn flat_cuts_go_along_z() {
        let cut = Cut { is_flat: true, ..cut(Shape::Box, [2.0, 1.0, 3.0], 12, 5) };
        for face in cells(&cut).iter().flat_map(|cell| &cell.faces) {
            assert!(face.is_outside || face.normal.z == 0.0, "{face:?}");
        }
    }

    #[test]
    fn dust_is_left_out() {
        assert!(cells(&cut(Shape::Box, [0.01, 0.01, 0.01], 64, 1)).is_empty());
    }

    #[test]
    fn a_number_from_a_damaged_file_does_not_take_all_the_memory() {
        let cut = cut(Shape::Box, [1.0; 3], u32::MAX, 1);
        assert_eq!(cut.cells().len(), MAX_PIECES as usize);
    }

    #[test]
    fn the_same_numbers_give_the_same_bits_on_every_system() {
        let cell = cut(Shape::Ball, [2.0; 3], 12, 7).cells()[3].clone().unwrap();
        let bits = cell.middle().unwrap().to_array().map(f32::to_bits);
        assert_eq!(bits, [0x3f04_7702, 0x3dd0_dcd0, 0x3f0a_2163], "{bits:x?}");
    }

    #[test]
    fn several_cores_cut_the_same_pieces_as_one() {
        for (shape, size) in SHAPES {
            for pieces in [2, 15, 16, 64] {
                let cut = cut(shape, size, pieces, 3);
                let points = cut.points();
                let alone: Vec<_> = points.iter().map(|it| cut.around(*it, &points)).collect();
                assert_eq!(cut.cells(), alone, "{cut:?}");
            }
        }
    }

    #[test]
    fn a_piece_shrinks_only_at_its_end() {
        let piece = |seconds_left| {
            Piece { cut: cut(Shape::Box, [1.0; 3], 2, 0), number: 0, seconds_left }.scale(9.0).z
        };
        assert_eq!([None, Some(9.0), Some(0.25), Some(-1.0)].map(piece), [1.0, 1.0, 0.5, 0.0]);
    }
}
