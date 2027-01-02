//! Gives loose thin pieces, such as blades of grass and leaves, the area that a step takes away.
//!
//! A blade less than a pixel wide is not seen to go, but a meadow is seen to lose all of them. So
//! those that stay become as much wider as is needed for all of them to cover the same as before.
//! Nanite calls this to preserve area.
// Each list has one entry for each corner or place, and the numbers that go around come from them.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;
use std::f32::consts::PI;

use glam::Vec3;

use crate::detail::Work;
use crate::layers::first_of;

/// The normals of a flat piece add up to more than this share of its area.
const ROUND: f32 = 0.5;

/// A piece that is joined to nothing else, and how it becomes wider.
struct Loose {
    triangles: Vec<[u32; 3]>,
    middle: Vec3,
    /// Along the surface, across its length.
    side: Vec3,
    /// How far from its middle it goes to that side.
    half: f32,
    /// How long it is.
    long: f32,
    /// Twice its area.
    area: f32,
    /// Whether it is seen from all around, such as a twig.
    is_round: bool,
    /// How much of that it gains for each metre that it goes to the sides.
    gains: f32,
    /// How far a corner may still go without being more wrong than the step.
    room: f32,
}

impl Work<'_> {
    /// Twice the area of its triangles.
    pub(crate) fn area(&self) -> f32 {
        self.triangles.iter().map(|it| self.across(it).length()).sum()
    }

    /// As long as twice the area of a triangle, away from it.
    fn across(&self, triangle: &[u32; 3]) -> Vec3 {
        let [a, b, c] = triangle.map(|it| self.points[self.place_of[it as usize] as usize]);
        (b - a).cross(c - a)
    }

    /// Leaves out whole loose pieces, the thinnest first, until `goal` triangles are left. It is
    /// for those that have no simpler form, such as twigs.
    pub(crate) fn drop_loose(&mut self, goal: usize, largest: f32) {
        let mut loose = self.take_loose();
        let thick = |piece: &Loose| piece.area / piece.long;
        loose.sort_by(|a, b| thick(a).total_cmp(&thick(b)));
        let mut left =
            self.triangles.len() + loose.iter().map(|it| it.triangles.len()).sum::<usize>();
        for piece in loose {
            if left > goal && thick(&piece) <= largest {
                left -= piece.triangles.len();
                self.mistake = self.mistake.max(thick(&piece));
                // Of one that goes around, only half is seen from any place.
                let around = if piece.is_round { PI } else { 1.0 };
                self.outline = self.outline.max(thick(&piece) / around);
            } else {
                self.triangles.extend(piece.triangles);
            }
        }
    }

    /// Takes the loose pieces out, and returns them as wide as is needed to cover `lost` more.
    pub(crate) fn widen(&mut self, lost: f32) -> Option<Work<'static>> {
        let loose = self.take_loose();
        let gained: f32 = loose.iter().map(|it| it.gains).sum();
        let mut wide = Work::default();
        for piece in loose {
            let far = (lost / gained).min(piece.room);
            if far > 0.0 {
                self.outline = self.outline.max(far);
                wide.add_wider(self, &piece, far);
            } else {
                self.triangles.extend(piece.triangles);
            }
        }
        wide.add_planes();
        (!wide.triangles.is_empty()).then_some(wide)
    }

    /// The piece that each place is of.
    pub(crate) fn pieces(&self) -> Vec<u32> {
        let mut of: Vec<u32> = (0..self.points.len() as u32).collect();
        let places = |triangle: &[u32; 3]| triangle.map(|it| self.place_of[it as usize]);
        for [a, b, c] in self.triangles.iter().map(places) {
            for (one, other) in [(a, b), (b, c)] {
                let (one, other) = (first_of(&mut of, one), first_of(&mut of, other));
                of[one.max(other) as usize] = one.min(other);
            }
        }
        (0..of.len() as u32).map(|place| first_of(&mut of, place)).collect()
    }

    /// Twice the area that its pieces lost, those that lost more than half of theirs, when only the
    /// triangles of `after` are left.
    pub(crate) fn area_gone(&self, after: &[[u32; 3]]) -> f32 {
        let pieces = self.pieces();
        let mut areas = vec![(0.0_f32, 0.0_f32); self.points.len()];
        let piece_of = |it: &[u32; 3]| pieces[self.place_of[it[0] as usize] as usize] as usize;
        for triangle in &self.triangles {
            areas[piece_of(triangle)].0 += self.across(triangle).length();
        }
        for triangle in after {
            areas[piece_of(triangle)].1 += self.across(triangle).length();
        }
        let gone = areas.into_iter().filter(|(before, after)| *after < before / 2.0);
        gone.map(|(before, after)| before - after).sum()
    }

    fn take_loose(&mut self) -> Vec<Loose> {
        let of = self.pieces();
        let mut pieces: BTreeMap<u32, Vec<[u32; 3]>> = BTreeMap::new();
        for triangle in &self.triangles {
            let piece = of[self.place_of[triangle[0] as usize] as usize];
            pieces.entry(piece).or_default().push(*triangle);
        }
        let (mut loose, mut others) = (Vec::new(), Vec::new());
        for triangles in pieces.into_values() {
            match self.loose(&triangles) {
                Some(piece) => loose.push(Loose { triangles, ..piece }),
                None => others.extend(triangles),
            }
        }
        self.triangles = others;
        loose
    }

    /// How a piece becomes wider, or nothing when it has places that stay or no side to go to.
    fn loose(&self, triangles: &[[u32; 3]]) -> Option<Loose> {
        let places = triangles.as_flattened().iter().map(|it| self.place_of[*it as usize] as usize);
        if places.clone().any(|place| self.fixed[place]) {
            return None;
        }
        let points = places.clone().map(|place| self.points[place]);
        let (low, high) = points
            .clone()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), it| (a.min(it), b.max(it)));
        let middle = low.midpoint(high);
        let from_middle = points.map(|it| it - middle);
        let longest = |a: Vec3, b: Vec3| if b.length() > a.length() { b } else { a };
        let along = from_middle.clone().fold(Vec3::ZERO, longest);
        let across = triangles.iter().map(|it| self.across(it));
        let area = across.clone().map(Vec3::length).sum::<f32>();
        // One that is seen from all around has no side of its own.
        let normal: Vec3 = across.clone().sum();
        let is_round = normal.length() < area * ROUND;
        let normal = if is_round { across.fold(Vec3::ZERO, longest) } else { normal };
        let side = normal.cross(along).normalize_or_zero();
        let half = from_middle.map(|it| it.dot(side).abs()).fold(0.0, f32::max);
        let room = places.map(|it| {
            let may_cross = self.mistake >= self.crossing[it];
            if may_cross { f32::INFINITY } else { self.room[it] }
        });
        let room = room.fold(self.mistake, f32::min);
        let double = |it: &u32| {
            let point = self.points[self.place_of[*it as usize] as usize];
            point + side * (point - middle).dot(side)
        };
        let doubled = triangles.iter().map(|it| {
            let [a, b, c] = it.each_ref().map(double);
            (b - a).cross(c - a).length()
        });
        let gains = (doubled.sum::<f32>() - area).max(0.0) / half;
        let (triangles, long) = (Vec::new(), low.distance(high));
        (half > 0.0).then_some(Loose {
            triangles,
            middle,
            side,
            half,
            long,
            area,
            is_round,
            gains,
            room,
        })
    }

    /// Adds a piece of `part` whose farthest corners go `far` to the sides.
    fn add_wider(&mut self, part: &Work, piece: &Loose, far: f32) {
        let mut corners: BTreeMap<u32, u32> = BTreeMap::new();
        let mut places: BTreeMap<u32, u32> = BTreeMap::new();
        for triangle in &piece.triangles {
            let triangle = triangle.map(|old| {
                *corners.entry(old).or_insert_with(|| {
                    let old_place = part.place_of[old as usize];
                    let place = *places.entry(old_place).or_insert_with(|| {
                        let old = old_place as usize;
                        let point = part.points[old];
                        let to_side = (point - piece.middle).dot(piece.side) / piece.half;
                        self.points.push(point + piece.side * (to_side * far));
                        self.fixed.push(false);
                        self.room.push(part.room[old] - far);
                        self.crossing.push(part.crossing[old]);
                        self.moved.push(part.moved[old]);
                        self.bent.push(part.bent[old]);
                        self.planes.push(Default::default());
                        self.points.len() as u32 - 1
                    });
                    let mut vertex = part.vertices[old as usize];
                    vertex.position = self.points[place as usize];
                    self.vertices.to_mut().push(vertex);
                    self.made_from.push(part.made_from[old as usize]);
                    self.place_of.push(place);
                    self.vertices.len() as u32 - 1
                })
            });
            self.triangles.push(triangle);
        }
    }

    /// Adds the corners and places of `other`, and returns its triangles.
    pub(crate) fn add(&mut self, other: &Work) -> Vec<[u32; 3]> {
        let (corners, places) = (self.vertices.len() as u32, self.points.len() as u32);
        self.vertices.to_mut().extend_from_slice(&other.vertices);
        self.made_from.extend(&other.made_from);
        self.place_of.extend(other.place_of.iter().map(|it| it + places));
        self.points.extend(&other.points);
        self.fixed.extend(&other.fixed);
        self.room.extend(&other.room);
        self.crossing.extend(&other.crossing);
        self.planes.extend(&other.planes);
        self.moved.extend(&other.moved);
        self.bent.extend(&other.bent);
        other.triangles.iter().map(|it| it.map(|corner| corner + corners)).collect()
    }
}
