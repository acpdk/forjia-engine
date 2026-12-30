//! Surfaces that lie almost one on another, such as the label of a bottle on its glass.
// Each list has one entry for each corner or place, and the numbers that go around come from them.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::{BTreeMap, BTreeSet};

use glam::Vec3;

use crate::{Mesh, Vertex, in_parallel};

/// Surfaces farther from each other than this share of the model cannot swap.
const NEAR: f32 = 0.01;
/// Two surfaces that look away from each other never hide one another: the cosine of 60 degrees.
const SAME_WAY: f32 = 0.5;
/// Surfaces nearer than this share of the distance above are in the same place, on no side.
const TOUCHING: f32 = 0.001;
/// Most triangles that one cell looks at.
const MOST_IN_CELL: usize = 1024;
/// Corners that a thread looks at in one go.
const CORNERS: usize = 4096;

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
    /// For each corner of each mesh, how large the piece that it is of is.
    pub(crate) sizes: Vec<Vec<f32>>,
}

/// A cube of space, as side as surfaces may be from each other.
type Cell = [i32; 3];

/// The triangles of each piece in each cell.
type Cells = BTreeMap<(Cell, u32), Vec<Face>>;

/// A triangle in a cell, and the piece that it is of.
#[derive(Clone, Copy, PartialEq)]
struct Face {
    piece: u32,
    mesh: u32,
    triangle: u32,
    /// A ball around it.
    middle: Vec3,
    radius: f32,
}

/// The nearest place of another piece to a corner.
struct Layer {
    mesh: usize,
    corner: u32,
    piece: u32,
    cell: Cell,
    face: Face,
    far: f32,
    /// On which side it is: 1 above, 2 under and 0 in the same place.
    side: u8,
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
        let sizes = pieces.sizes(meshes, &place_of);
        let side = low.distance(high) * NEAR;
        if pieces.is_one || side <= 0.0 {
            return Self { shared, gaps, sizes };
        }
        let piece_of =
            |mesh: usize, corner: u32| pieces.of[place_of[mesh][corner as usize] as usize];
        let cells = fill_cells(meshes, &piece_of, (low, side));
        let around = around_cells(&cells);
        let corners = (0..meshes.len()).flat_map(|mesh| {
            let count = meshes[mesh].vertices.len() as u32;
            (0..count).step_by(CORNERS).map(move |it| (mesh, it..count.min(it + CORNERS as u32)))
        });
        let corners: Vec<_> = corners.collect();
        let layers = in_parallel(&corners, |(mesh, corners)| {
            let mut found = Vec::new();
            for corner in corners.clone() {
                let vertex = &meshes[*mesh].vertices[corner as usize];
                let cell = cell_of(vertex.position, (low, side));
                let Some(near) = around.get(&cell) else { continue };
                let piece = piece_of(*mesh, corner);
                // What is seen from both sides is thin, such as leaves, and one may take the place
                // of another that looks the same.
                let is_leaf = meshes[*mesh].material.double_sided;
                let others = near.iter().filter(|(it, _)| *it != piece);
                let others = others.flat_map(|(_, faces)| *faces);
                let others = others.filter(|it| !is_leaf || it.mesh as usize != *mesh);
                let nearest = nearest_layers(meshes, vertex, others, side);
                found.extend(nearest.into_iter().map(|(face, far, side)| Layer {
                    mesh: *mesh,
                    corner,
                    piece,
                    cell,
                    face,
                    far,
                    side,
                }));
            }
            found
        });
        let layers: Vec<Layer> = layers.into_iter().flatten().collect();
        // A piece that goes from one side of another to the other crosses it, as leaves do, and has
        // no order to keep.
        let mut sides: BTreeMap<(u32, u32, Cell), u8> = BTreeMap::new();
        for Layer { piece, face, cell, side, .. } in &layers {
            *sides.entry((*piece, face.piece, *cell)).or_default() |= side;
        }
        let crosses = |piece, other, cell| {
            let near = cells_around(cell).filter_map(|it| sides.get(&(piece, other, it)));
            near.fold(0, |all, it| all | it) == 3
        };
        let crossing: BTreeSet<_> =
            sides.keys().filter(|(piece, other, cell)| crosses(*piece, *other, *cell)).collect();
        for Layer { mesh, corner, piece, cell, face, far, .. } in &layers {
            if crossing.contains(&(*piece, face.piece, *cell)) {
                continue;
            }
            // The one under it may have no corner near.
            let under = corners_of(meshes, face).map(|it| (face.mesh as usize, it));
            for (mesh, corner) in under.into_iter().chain([(*mesh, *corner)]) {
                let gap = &mut gaps[mesh][corner as usize];
                *gap = gap.min(*far);
            }
        }
        Self { shared, gaps, sizes }
    }
}

fn cell_of(place: Vec3, (low, side): (Vec3, f32)) -> Cell {
    ((place - low) / side).to_array().map(|it| it as i32)
}

fn cells_around(cell: Cell) -> impl Iterator<Item = Cell> {
    let steps = (0..27).map(|it| [it % 3 - 1, it / 3 % 3 - 1, it / 9 - 1]);
    steps.map(move |step| [0, 1, 2].map(|axis| cell[axis].saturating_add(step[axis])))
}

fn corners_of(meshes: &[Mesh], face: &Face) -> [u32; 3] {
    let first = face.triangle as usize * 3;
    [0, 1, 2].map(|it| meshes[face.mesh as usize].indices[first + it])
}

/// The triangles of each piece in each cell.
fn fill_cells(
    meshes: &[Mesh],
    piece_of: &impl Fn(usize, u32) -> u32,
    (low, side): (Vec3, f32),
) -> Cells {
    let mut cells = Cells::new();
    for (index, mesh) in meshes.iter().enumerate() {
        for (triangle, corners) in (0..).zip(mesh.indices.as_chunks::<3>().0) {
            let [a, b, c] = corners.map(|it| mesh.vertices[it as usize].position);
            let middle = (a + b + c) / 3.0;
            let radius = [a, b, c].map(|it| it.distance(middle)).into_iter().fold(0.0, f32::max);
            let (piece, mesh) = (piece_of(index, corners[0]), index as u32);
            let face = Face { piece, mesh, triangle, middle, radius };
            // Enough places of it to be in every cell that it goes through.
            let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
            let steps = (longest / side * 2.0).ceil().clamp(1.0, 2.0 / NEAR) as u32;
            for (i, j) in (0..=steps).flat_map(|i| (0..=steps - i).map(move |j| (i, j))) {
                let share = |it: u32| it as f32 / steps as f32;
                let place = a + (b - a) * share(i) + (c - a) * share(j);
                let cell = cells.entry((cell_of(place, (low, side)), piece)).or_default();
                if cell.last() != Some(&face) && cell.len() < MOST_IN_CELL {
                    cell.push(face);
                }
            }
        }
    }
    cells
}

/// What is in each cell and the ones around it, when that is more than one piece.
fn around_cells(cells: &Cells) -> BTreeMap<Cell, Vec<(u32, &[Face])>> {
    let mut around = BTreeMap::new();
    for (cell, _) in cells.keys() {
        if around.contains_key(cell) {
            continue;
        }
        let near = cells_around(*cell).flat_map(|it| cells.range((it, 0)..=(it, u32::MAX)));
        let near: Vec<_> = near.map(|((_, piece), faces)| (*piece, &faces[..])).collect();
        around.insert(*cell, near);
    }
    around.retain(|_, near| near.iter().any(|(piece, _)| *piece != near[0].0));
    around
}

/// The nearest triangle of each other piece that looks the same way as `vertex`, how far it is and
/// on which side.
fn nearest_layers<'a>(
    meshes: &[Mesh],
    vertex: &Vertex,
    others: impl Iterator<Item = &'a Face>,
    side: f32,
) -> Vec<(Face, f32, u8)> {
    let mut found: Vec<(Face, f32, u8)> = Vec::new();
    for face in others {
        let last = found.iter().position(|(it, ..)| it.piece == face.piece);
        let least = last.map_or(side, |it| found[it].1);
        let reach = least + face.radius;
        if face.middle.distance_squared(vertex.position) >= reach * reach {
            continue;
        }
        let corners = corners_of(meshes, face);
        let corners = corners.map(|it| &meshes[face.mesh as usize].vertices[it as usize]);
        let normal: Vec3 = corners.iter().map(|it| it.normal).sum();
        let normal = normal.normalize_or_zero();
        if vertex.normal.dot(normal) < SAME_WAY {
            continue;
        }
        let nearest = nearest_in(corners.map(|it| it.position), vertex.position);
        let away = nearest - vertex.position;
        let far = away.length();
        if far >= least {
            continue;
        }
        let which = match away.dot(vertex.normal + normal) {
            _ if far < side * TOUCHING => 0,
            above if above > 0.0 => 1,
            _ => 2,
        };
        match last {
            Some(last) => found[last] = (*face, far, which),
            None => found.push((*face, far, which)),
        }
    }
    found
}

/// The place of a triangle nearest to `point`.
fn nearest_in([a, b, c]: [Vec3; 3], point: Vec3) -> Vec3 {
    let across = (b - a).cross(c - a);
    let on_line = |from: Vec3, to: Vec3| {
        let side = to - from;
        let share = (point - from).dot(side) / side.length_squared().max(f32::MIN_POSITIVE);
        from + side * share.clamp(0.0, 1.0)
    };
    let sides = [(a, b), (b, c), (c, a)];
    let is_inside =
        sides.iter().all(|(from, to)| (*to - *from).cross(point - *from).dot(across) >= 0.0);
    if is_inside && across != Vec3::ZERO {
        return point - across * ((point - a).dot(across) / across.length_squared());
    }
    let nearer = |one: Vec3, other: Vec3| {
        if other.distance_squared(point) < one.distance_squared(point) { other } else { one }
    };
    let [first, second, third] = sides.map(|(from, to)| on_line(from, to));
    nearer(nearer(first, second), third)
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

    /// The diagonal of the box around the piece of each corner.
    fn sizes(&self, meshes: &[Mesh], place_of: &[Vec<u32>]) -> Vec<Vec<f32>> {
        let mut boxes = vec![(Vec3::INFINITY, Vec3::NEG_INFINITY); self.of.len()];
        for (mesh, place_of) in meshes.iter().zip(place_of) {
            for (vertex, place) in mesh.vertices.iter().zip(place_of) {
                let (low, high) = &mut boxes[self.of[*place as usize] as usize];
                (*low, *high) = (low.min(vertex.position), high.max(vertex.position));
            }
        }
        let size = |place: &u32| {
            let (low, high) = boxes[self.of[*place as usize] as usize];
            low.distance(high)
        };
        place_of.iter().map(|place_of| place_of.iter().map(size).collect()).collect()
    }
}

/// The first place of a piece, and makes the way to it shorter.
pub(crate) fn first_of(of: &mut [u32], mut place: u32) -> u32 {
    while of[place as usize] != place {
        of[place as usize] = of[of[place as usize] as usize];
        place = of[place as usize];
    }
    place
}
