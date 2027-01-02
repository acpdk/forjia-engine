use std::collections::BTreeMap;

use glam::{IVec3, Vec3, Vec4};

/// Cells along each side of a cube, and places, which are at their corners.
pub(crate) const CELLS: i32 = 4;
pub(crate) const PLACES: usize = 125;
/// How far from a surface its light is read, in cells, so that what is behind a wall counts little. As in
/// `prepared.wgsl`.
pub(crate) const RAISED: f32 = 0.3;

/// Places in the air whose light is kept, in cubes only where there are surfaces. The cells of each level
/// have half the side of those before.
pub(crate) struct Cubes {
    /// Metres of a side of the cells of the first level.
    pub(crate) coarsest: f32,
    /// For each level, the number of each cube, by its place in cubes.
    pub(crate) levels: Vec<BTreeMap<[i32; 3], usize>>,
    /// The places of each cube, along x, then y, then z. Cubes beside each other share them.
    pub(crate) cubes: Vec<[u32; PLACES]>,
    /// The level of each place, and where it is, in cells.
    pub(crate) places: Vec<(usize, IVec3)>,
    known: BTreeMap<(usize, [i32; 3]), u32>,
}

/// The eight places around a point, and how much each one counts.
#[derive(Clone, Copy)]
pub(crate) struct Read {
    pub(crate) level: usize,
    pub(crate) cube: usize,
    pub(crate) places: [u32; 8],
    pub(crate) shares: [f32; 8],
}

impl Read {
    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, f32)> {
        self.places.iter().map(|it| *it as usize).zip(self.shares)
    }

    /// What is read there of a light that is `x`, on a surface that looks at `normal`.
    pub(crate) fn light(&self, x: &[Vec4], normal: Vec3) -> f32 {
        self.iter().map(|(place, share)| x[place].dot(normal.extend(1.0)) * share).sum()
    }
}

impl Cubes {
    pub(crate) fn new(coarsest: f32) -> Self {
        let (levels, cubes, places) = (Vec::new(), Vec::new(), Vec::new());
        Self { coarsest, levels, cubes, places, known: BTreeMap::new() }
    }

    /// Metres of a side of a cell.
    pub(crate) fn cell(&self, level: usize) -> f32 {
        self.coarsest / (1_u32 << level) as f32
    }

    pub(crate) fn place(&self, index: usize) -> Vec3 {
        let (level, at) = self.places[index];
        at.as_vec3() * self.cell(level)
    }

    /// The place beside another along an axis.
    pub(crate) fn beside(&self, index: usize, step: IVec3) -> Option<usize> {
        let (level, at) = self.places[index];
        self.known.get(&(level, (at + step).to_array())).map(|it| *it as usize)
    }

    /// Where a surface is read in a level: its cube, and its place in it in cells.
    fn at(&self, level: usize, place: Vec3, normal: Vec3) -> (IVec3, Vec3) {
        let at = place / self.cell(level) + normal * RAISED;
        let cube = (at / CELLS as f32).floor().as_ivec3();
        (cube, at - (cube * CELLS).as_vec3())
    }

    /// Adds the cube that a surface needs in a level, if it is not there.
    pub(crate) fn add(&mut self, level: usize, place: Vec3, normal: Vec3) {
        if self.levels.len() <= level {
            self.levels.resize(level + 1, BTreeMap::new());
        }
        let cube = self.at(level, place, normal).0;
        if self.levels[level].contains_key(&cube.to_array()) {
            return;
        }
        let side = CELLS + 1;
        let places = std::array::from_fn(|index| {
            let index = index as i32;
            let inside = IVec3::new(index % side, index / side % side, index / (side * side));
            let at = cube * CELLS + inside;
            let next = self.places.len() as u32;
            *self.known.entry((level, at.to_array())).or_insert_with(|| {
                self.places.push((level, at));
                next
            })
        });
        self.levels[level].insert(cube.to_array(), self.cubes.len());
        self.cubes.push(places);
    }

    /// Where the light of a surface is read: the finest cube that is there.
    pub(crate) fn read(&self, place: Vec3, normal: Vec3) -> Option<Read> {
        self.read_below(self.levels.len(), place, normal)
    }

    /// The same with only the levels before one.
    fn read_below(&self, end: usize, place: Vec3, normal: Vec3) -> Option<Read> {
        (0..end).rev().find_map(|level| {
            let (cube, inside) = self.at(level, place, normal);
            let cube = *self.levels[level].get(&cube.to_array())?;
            let first = inside.floor().clamp(Vec3::ZERO, Vec3::splat((CELLS - 1) as f32));
            let part = inside - first;
            let mut read = Read { level, cube, places: [0; 8], shares: [0.0; 8] };
            for corner in 0..8 {
                let step = corner_of(corner);
                let at = first.as_ivec3() + step;
                let index = at.x + (at.y + at.z * (CELLS + 1)) * (CELLS + 1);
                read.places[corner] = self.cubes[cube][index as usize];
                let share = Vec3::select(step.cmpeq(IVec3::ONE), part, 1.0 - part);
                read.shares[corner] = share.element_product();
            }
            Some(read)
        })
    }

    /// The places at the edge of what is finer, and where the coarser cubes beside them say the same.
    pub(crate) fn seams(&self) -> Vec<(usize, Read)> {
        let is_edge = |level: usize, at: IVec3| {
            (0..8).any(|corner| {
                let cube = (at - corner_of(corner)).div_euclid(IVec3::splat(CELLS));
                !self.levels[level].contains_key(&cube.to_array())
            })
        };
        let places = self.places.iter().enumerate();
        places
            .filter(|(_, (level, at))| *level > 0 && is_edge(*level, *at))
            .filter_map(|(index, (level, _))| {
                Some((index, self.read_below(*level, self.place(index), Vec3::ZERO)?))
            })
            .collect()
    }
}

fn corner_of(index: usize) -> IVec3 {
    let index = index as i32;
    IVec3::new(index & 1, index >> 1 & 1, index >> 2)
}
