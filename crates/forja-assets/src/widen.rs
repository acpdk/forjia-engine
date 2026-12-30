//! Gives loose thin pieces, such as blades of grass and leaves, the area that a step takes away.
//!
//! A blade less than a pixel wide is not seen to go, but a meadow is seen to lose all of them. So
//! those that stay become as much wider as is needed for all of them to cover the same as before.
//! Nanite calls this to preserve area.
// Each list has one entry for each corner or place, and the numbers that go around come from them.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;

use glam::Vec3;

use crate::detail::Work;
use crate::layers::first_of;

/// A piece that is joined to nothing else, and how it becomes wider.
struct Loose {
    triangles: Vec<[u32; 3]>,
    middle: Vec3,
    /// Along the surface, across its length.
    side: Vec3,
    /// How far from its middle it goes to that side.
    half: f32,
    area: f32,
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

    /// Takes the loose pieces out, and returns them as wide as is needed to cover `lost` more.
    pub(crate) fn widen(&mut self, lost: f32) -> Option<Work<'static>> {
        let loose = self.take_loose();
        let gained: f32 = loose.iter().map(|it| it.area / it.half).sum();
        let mut wide = Work::default();
        for piece in loose {
            let far = (lost / gained).min(piece.room);
            if far > 0.0 {
                wide.add_wider(self, &piece, far);
            } else {
                self.triangles.extend(piece.triangles);
            }
        }
        wide.add_planes();
        (!wide.triangles.is_empty()).then_some(wide)
    }

    fn take_loose(&mut self) -> Vec<Loose> {
        let mut of: Vec<u32> = (0..self.points.len() as u32).collect();
        let places = |triangle: &[u32; 3]| triangle.map(|it| self.place_of[it as usize]);
        for [a, b, c] in self.triangles.iter().map(places) {
            for (one, other) in [(a, b), (b, c)] {
                let (one, other) = (first_of(&mut of, one), first_of(&mut of, other));
                of[one.max(other) as usize] = one.min(other);
            }
        }
        let mut pieces: BTreeMap<u32, Vec<[u32; 3]>> = BTreeMap::new();
        for triangle in &self.triangles {
            let [place, ..] = places(triangle);
            pieces.entry(first_of(&mut of, place)).or_default().push(*triangle);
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
        let normal: Vec3 = triangles.iter().map(|it| self.across(it)).sum();
        let side = normal.cross(along).normalize_or_zero();
        let half = from_middle.map(|it| it.dot(side).abs()).fold(0.0, f32::max);
        let room = places.map(|it| self.room[it]);
        let room = room.fold(self.mistake, f32::min);
        let area = triangles.iter().map(|it| self.across(it).length()).sum();
        let triangles = Vec::new();
        (half > 0.0).then_some(Loose { triangles, middle, side, half, area, room })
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
                        self.moved.push(part.moved[old]);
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
        self.planes.extend(&other.planes);
        self.moved.extend(&other.moved);
        other.triangles.iter().map(|it| it.map(|corner| corner + corners)).collect()
    }
}
