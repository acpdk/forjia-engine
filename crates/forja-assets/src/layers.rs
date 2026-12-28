//! Surfaces that lie almost one on another, such as the label of a bottle on its glass.
// Each list has one entry for each corner or place, and the numbers that go around come from them.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;

use glam::Vec3;

use crate::{Mesh, Vertex};

/// Surfaces farther from each other than this share of the model cannot swap.
const NEAR: f32 = 0.01;
/// Corners of one surface that are looked at in each cell, and of all of them.
const MOST_OF_ONE: usize = 4;
const MOST_IN_CELL: usize = 32;
/// Two surfaces that look away from each other never hide one another: the cosine of 60 degrees.
const SAME_WAY: f32 = 0.5;

/// The numbers of a place, the same for 0 and -0.
pub(crate) type Bits = [u32; 3];

pub(crate) fn bits(place: Vec3) -> Bits {
    place.to_array().map(|it| (it + 0.0).to_bits())
}

/// What the surfaces of a model have to do with each other.
pub(crate) struct Layers {
    /// Places that several meshes have, in order.
    pub(crate) shared: Vec<Bits>,
    /// For each corner of each mesh, how far the nearest surface is that looks the same way and is
    /// not joined to its own.
    pub(crate) gaps: Vec<Vec<f32>>,
}

/// A corner of a surface that is in one piece.
struct Sample {
    mesh: usize,
    piece: u32,
    position: Vec3,
    normal: Vec3,
}

impl Layers {
    pub(crate) fn new(meshes: &[Mesh], [low, high]: [Vec3; 2]) -> Self {
        let mut order: Vec<(Bits, u32, u32)> = Vec::new();
        for (index, mesh) in (0..).zip(meshes) {
            let corners = (0..).zip(&mesh.vertices);
            order.extend(corners.map(|(corner, it)| (bits(it.position), index, corner)));
        }
        order.sort_unstable();
        let counts = meshes.iter().map(|mesh| mesh.vertices.len());
        let mut place_of: Vec<Vec<u32>> = counts.clone().map(|count| vec![0; count]).collect();
        let (mut shared, mut places) = (Vec::new(), 0_u32);
        for (index, (place, mesh, corner)) in order.iter().enumerate() {
            let last = index.checked_sub(1).map(|it| order[it]);
            if last.is_none_or(|(it, ..)| it != *place) {
                places += 1;
            } else if last.is_some_and(|(_, it, _)| it != *mesh) && shared.last() != Some(place) {
                shared.push(*place);
            }
            place_of[*mesh as usize][*corner as usize] = places - 1;
        }
        drop(order);
        let mut gaps: Vec<Vec<f32>> = counts.map(|count| vec![f32::INFINITY; count]).collect();
        let pieces = Pieces::new(meshes, &place_of, places);
        let side = low.distance(high) * NEAR;
        if pieces.is_one || side <= 0.0 {
            return Self { shared, gaps };
        }
        let cell_of =
            |vertex: &Vertex| ((vertex.position - low) / side).to_array().map(|it| it as i32);
        let piece_of = |mesh: usize, corner: usize| pieces.of[place_of[mesh][corner] as usize];
        let mut cells: BTreeMap<[i32; 3], Vec<Sample>> = BTreeMap::new();
        for (index, mesh) in meshes.iter().enumerate() {
            for (corner, vertex) in mesh.vertices.iter().enumerate() {
                let cell = cells.entry(cell_of(vertex)).or_default();
                let piece = piece_of(index, corner);
                let of_one = cell.iter().filter(|it| it.piece == piece).count();
                if of_one < MOST_OF_ONE && cell.len() < MOST_IN_CELL {
                    let Vertex { position, normal, .. } = *vertex;
                    cell.push(Sample { mesh: index, piece, position, normal });
                }
            }
        }
        let around = around_cells(&cells);
        for (index, mesh) in meshes.iter().enumerate() {
            for (corner, vertex) in mesh.vertices.iter().enumerate() {
                let Some(near) = around.get(&cell_of(vertex)) else { continue };
                let piece = piece_of(index, corner);
                // What is seen from both sides is thin, such as leaves, and one may take the place of
                // another that looks the same.
                let is_leaf = mesh.material.double_sided;
                let others = near.iter().filter(|it| it.piece != piece);
                let others = others.filter(|it| !is_leaf || it.mesh != index);
                gaps[index][corner] = nearest_layer(vertex, others, side);
            }
        }
        Self { shared, gaps }
    }
}

/// What is in each cell and the ones around it, when that is more than one piece.
fn around_cells(cells: &BTreeMap<[i32; 3], Vec<Sample>>) -> BTreeMap<[i32; 3], Vec<&Sample>> {
    let around = cells.keys().filter_map(|cell| {
        let steps = (0..27).map(|it| [it % 3 - 1, it / 3 % 3 - 1, it / 9 - 1]);
        let near = steps.map(|step| [0, 1, 2].map(|axis| cell[axis].saturating_add(step[axis])));
        let found: Vec<_> = near.filter_map(|it| cells.get(&it)).flatten().collect();
        let first = found.first()?.piece;
        found.iter().any(|it| it.piece != first).then_some((*cell, found))
    });
    around.collect()
}

/// How far the nearest other piece is that lies along the surface at `vertex`. One that goes from one
/// side of it to the other crosses it, as leaves do, and has no order to keep.
fn nearest_layer<'a>(
    vertex: &Vertex,
    others: impl Iterator<Item = &'a &'a Sample>,
    side: f32,
) -> f32 {
    let mut found: Vec<(u32, f32, f32)> = Vec::new();
    for other in others {
        let away = other.position - vertex.position;
        if vertex.normal.dot(other.normal) < SAME_WAY || away.length() > side {
            continue;
        }
        // Between both normals, so that how much the surfaces bend does not count.
        let above = away.dot((vertex.normal + other.normal).normalize_or_zero());
        match found.iter_mut().find(|(it, ..)| *it == other.piece) {
            Some((_, low, high)) => (*low, *high) = (low.min(above), high.max(above)),
            None => found.push((other.piece, above, above)),
        }
    }
    let layers = found.iter().filter(|(_, low, high)| low.signum() == high.signum());
    layers.map(|(_, low, high)| low.abs().min(high.abs())).fold(f32::INFINITY, f32::min)
}

/// Which places are joined by triangles.
struct Pieces {
    of: Vec<u32>,
    is_one: bool,
}

impl Pieces {
    fn new(meshes: &[Mesh], place_of: &[Vec<u32>], places: u32) -> Self {
        let mut of: Vec<u32> = (0..places).collect();
        for (mesh, place_of) in meshes.iter().zip(place_of) {
            for triangle in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|corner| place_of[corner as usize]);
                for (one, other) in [(a, b), (b, c)] {
                    let (one, other) = (first_of(&mut of, one), first_of(&mut of, other));
                    of[one.max(other) as usize] = one.min(other);
                }
            }
        }
        for place in 0..places {
            of[place as usize] = first_of(&mut of, place);
        }
        let is_one = of.iter().all(|piece| *piece == 0);
        Self { of, is_one }
    }
}

/// The first place of a piece, and makes the way to it shorter.
fn first_of(of: &mut [u32], mut place: u32) -> u32 {
    while of[place as usize] != place {
        of[place as usize] = of[of[place as usize] as usize];
        place = of[place as usize];
    }
    place
}
