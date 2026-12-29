//! Finds the surface of a program as triangles: space is cut in halves where the surface may be, and
//! each small cell with a piece of it gets one corner, moved onto the surface.

use std::collections::BTreeMap;

use forja_assets::{Material, Mesh, Model, Vertex, in_parallel};
use glam::{IVec3, Vec3};

use crate::{EVERYWHERE, Made, MadeError, Near};

/// Half the side of the space where a thing may be, in metres.
const REACH: f32 = 256.0;
/// Cells along each side of a block, which is computed at once.
const SIDE: i32 = 8;
/// Blocks along each side of a group.
const GROUP: i32 = 2;
/// How much farther than it says the surface may be found, because noise and bent space change how
/// true a distance is.
const DOUBT: f32 = 1.5;
/// Blocks along the longest side while its size is looked for.
const ROUGH: f32 = 12.0;
/// Triangles that a block that may have a piece of the surface ends with, more or less.
const TRIANGLES_IN_BLOCK: usize = 75;
const MAX_BLOCKS: usize = 200_000;
const NOBODY: u32 = u32::MAX;

/// Cubes that may have a piece of the surface: the corner of each one, counted in sides.
struct Cubes {
    side: f32,
    at: Vec<IVec3>,
}

impl Cubes {
    fn halve(&self) -> Self {
        let parts = (0..8).map(|it| IVec3::new(it & 1, (it >> 1) & 1, it >> 2));
        let parts: Vec<_> = parts.collect();
        let at = self.at.iter().flat_map(|it| parts.iter().map(move |part| *it * 2 + *part));
        Self { side: self.side / 2.0, at: at.collect() }
    }

    fn keep(mut self, made: &Made, width: f32) -> Self {
        let side = self.side;
        let chunks: Vec<_> = self.at.chunks(4096).collect();
        let whole = made.near(EVERYWHERE, width);
        let kept = in_parallel(&chunks, |chunk| {
            let middles: Vec<_> = chunk.iter().map(|it| (it.as_vec3() + 0.5) * side).collect();
            let far = whole.distances(&middles);
            let reach = side * 0.5 * 3.0_f32.sqrt() * DOUBT;
            let near = chunk.iter().zip(far).filter(|(_, far)| far.abs() <= reach);
            near.map(|(at, _)| *at).collect::<Vec<_>>()
        });
        self.at = kept.concat();
        self
    }

    fn bounds(&self) -> [Vec3; 2] {
        let low = self.at.iter().copied().reduce(IVec3::min).unwrap_or_default();
        let high = self.at.iter().copied().reduce(IVec3::max).unwrap_or_default();
        [low.as_vec3() * self.side, (high + 1).as_vec3() * self.side]
    }
}

/// A block with the corners that it found.
struct Block {
    corners: Vec<Vec3>,
    /// The corner of each cell, or [`NOBODY`].
    of_cell: Vec<u32>,
    /// The edges that the surface crosses: cell, axis, and whether the inside is at its start.
    crossed: Vec<(IVec3, usize, bool)>,
}

fn index_in(at: IVec3, side: i32) -> usize {
    ((at.z * side + at.y) * side + at.x) as usize
}

fn places(side: i32) -> impl Iterator<Item = IVec3> {
    (0..side)
        .flat_map(move |z| (0..side).flat_map(move |y| (0..side).map(move |x| IVec3::new(x, y, z))))
}

/// The corners of the cells of a block that starts at `start`, with cells of `cell` metres.
fn surface_in(near: &Near, start: Vec3, cell: f32) -> Block {
    // First every second point, and then all those around the cells where the surface may be.
    let mut far = [f32::NAN; ((SIDE + 1) * (SIDE + 1) * (SIDE + 1)) as usize];
    let compute = |far: &mut [f32], wanted: &[IVec3]| {
        let points: Vec<_> = wanted.iter().map(|it| start + it.as_vec3() * cell).collect();
        for (at, found) in wanted.iter().zip(near.distances(&points)) {
            far[index_in(*at, SIDE + 1)] = found;
        }
    };
    let coarse: Vec<_> = places(SIDE / 2 + 1).map(|it| it * 2).collect();
    compute(&mut far, &coarse);
    let mut is_wanted = [false; ((SIDE + 1) * (SIDE + 1) * (SIDE + 1)) as usize];
    let mut are_near = [false; ((SIDE / 2) * (SIDE / 2) * (SIDE / 2)) as usize];
    for at in places(SIDE / 2) {
        let corners = places(2).map(|it| far[index_in((at + it) * 2, SIDE + 1)]);
        let (low, high) = corners.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), it| {
            (low.min(it), high.max(it))
        });
        if low > cell * 1.5 || high < -cell * 1.5 {
            continue;
        }
        are_near[index_in(at, SIDE / 2)] = true;
        for it in places(3) {
            is_wanted[index_in(at * 2 + it, SIDE + 1)] = true;
        }
    }
    let wanted: Vec<_> = places(SIDE + 1)
        .filter(|it| {
            let index = index_in(*it, SIDE + 1);
            is_wanted[index] && far[index].is_nan()
        })
        .collect();
    compute(&mut far, &wanted);
    let far = |at: IVec3| far[index_in(at, SIDE + 1)];
    let mut block = Block {
        corners: Vec::new(),
        of_cell: vec![NOBODY; (SIDE * SIDE * SIDE) as usize],
        crossed: Vec::new(),
    };
    for at in places(SIDE).filter(|it| are_near[index_in(*it / 2, SIDE / 2)]) {
        let (mut sum, mut count) = (Vec3::ZERO, 0.0);
        for (axis, along) in [IVec3::X, IVec3::Y, IVec3::Z].into_iter().enumerate() {
            let (u, v) =
                ([IVec3::Y, IVec3::Z, IVec3::X][axis], [IVec3::Z, IVec3::X, IVec3::Y][axis]);
            for beside in [IVec3::ZERO, u, v, u + v] {
                let from = at + beside;
                let (a, b) = (far(from), far(from + along));
                if (a < 0.0) != (b < 0.0) {
                    sum += from.as_vec3() + along.as_vec3() * (a / (a - b));
                    count += 1.0;
                    if beside == IVec3::ZERO {
                        block.crossed.push((at, axis, a < 0.0));
                    }
                }
            }
        }
        if count > 0.0 {
            block.of_cell[index_in(at, SIDE)] = block.corners.len() as u32;
            block.corners.push(start + sum / count * cell);
        }
    }
    block
}

/// Moves corners onto the surface, and says where it looks there.
fn settle(near: &Near, corners: &mut [Vec3], cell: f32) -> Vec<Vec3> {
    let found = near.slopes(corners);
    for (at, (far, slope)) in corners.iter_mut().zip(found) {
        let steep = slope.length_squared().max(0.25);
        // Not farther than its cell, so that no triangle turns over.
        *at -= (slope * (far / steep)).clamp_length_max(cell * 0.6);
    }
    let slopes = near.slopes(corners);
    slopes.into_iter().map(|(_, slope)| slope.try_normalize().unwrap_or(Vec3::Y)).collect()
}

/// How open each corner is: 1 where nothing is near, 0 at the bottom of a deep hole.
fn openness(around: &[(f32, Near)], corners: &[Vec3], normals: &[Vec3]) -> Vec<f32> {
    let mut open = vec![0.0; corners.len()];
    for (step, near) in around {
        let places: Vec<_> =
            corners.iter().zip(normals).map(|(at, normal)| *at + *normal * *step).collect();
        for (open, far) in open.iter_mut().zip(near.distances(&places)) {
            *open += (far / step).clamp(0.0, 1.0) / around.len() as f32;
        }
    }
    open
}

/// What of a thing collides.
#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    /// Its lowest and highest corner, as it is drawn.
    pub bounds: [Vec3; 2],
    /// The corners of its triangles.
    pub corners: Vec<Vec3>,
    /// The three corners of each one, counter-clockwise seen from outside.
    pub triangles: Vec<[u32; 3]>,
}

/// The surface, without how it looks.
struct Surface {
    corners: Vec<Vec3>,
    normals: Vec<Vec3>,
    /// Three for each triangle, counter-clockwise seen from outside.
    indices: Vec<u32>,
    /// How wide the triangles are.
    cell: f32,
}

/// The cubes that may have a piece of the surface, as small as so many triangles need.
fn cubes_of(made: &Made, triangles: usize) -> Result<Cubes, MadeError> {
    let mut cubes = Cubes { side: REACH, at: places(2).map(|it| it - 1).collect() };
    let mut longest = 0.0;
    while longest / cubes.side < ROUGH {
        let halves = cubes.halve();
        let width = halves.side * 0.05;
        cubes = halves.keep(made, width);
        if cubes.at.is_empty() {
            return Err(MadeError::whole(
                "`shape` has no surface",
                "It must be negative inside the thing and positive outside, in metres.",
            ));
        }
        let [low, high] = cubes.bounds();
        longest = (high - low).max_element();
        if cubes.at.len() > MAX_BLOCKS {
            return Err(too_large());
        }
    }
    if longest > REACH * 1.5 {
        return Err(MadeError::whole(
            "the thing does not end",
            "Cut it with `meet(shape, box(p, half))`, or do not repeat it without an end.",
        ));
    }
    // Each time a cube is halved there are about four times as many with a piece of the surface.
    while cubes.at.len() * 4 * TRIANGLES_IN_BLOCK <= triangles {
        let halves = cubes.halve();
        let width = halves.side / SIDE as f32;
        cubes = halves.keep(made, width);
    }
    Ok(cubes)
}

/// What each cube has, with where its corners look. It changes their order.
fn blocks_in(made: &Made, cubes: &mut Cubes) -> Vec<(Block, Vec<Vec3>)> {
    let cell = cubes.side / SIDE as f32;
    let side = cubes.side;
    // The blocks beside each other share what of the program is not the same in all of them.
    let mut groups: BTreeMap<_, Vec<IVec3>> = BTreeMap::new();
    for at in &cubes.at {
        groups.entry((*at).div_euclid(IVec3::splat(GROUP)).to_array()).or_default().push(*at);
    }
    let groups: Vec<_> = groups.into_values().collect();
    cubes.at = groups.concat();
    let blocks = in_parallel(&groups, |group| {
        let low = group.iter().copied().reduce(IVec3::min).unwrap_or_default().as_vec3() * side;
        let high = group.iter().copied().reduce(IVec3::max).unwrap_or_default().as_vec3() * side;
        let near = made.near([low - cell, high + side + cell], cell);
        let of_block = |at: &IVec3| {
            let mut block = surface_in(&near, at.as_vec3() * side, cell);
            let normals = settle(&near, &mut block.corners, cell);
            (block, normals)
        };
        group.iter().map(of_block).collect::<Vec<_>>()
    });
    blocks.into_iter().flatten().collect()
}

/// The lowest and the highest corner of the surface with so many triangles, which only takes the cubes
/// that are farthest out.
fn bounds_with(made: &Made, triangles: usize) -> Result<[Vec3; 2], MadeError> {
    let cubes = cubes_of(made, triangles)?;
    let mut bounds = [Vec3::INFINITY, Vec3::NEG_INFINITY];
    for way in Vec3::AXES.into_iter().flat_map(|axis| [axis, -axis]) {
        let mut layers: BTreeMap<i32, Vec<IVec3>> = BTreeMap::new();
        for at in &cubes.at {
            layers.entry(-at.dot(way.as_ivec3())).or_default().push(*at);
        }
        for at in layers.into_values() {
            let mut layer = Cubes { side: cubes.side, at };
            let blocks = blocks_in(made, &mut layer);
            let corners: Vec<_> = blocks.into_iter().flat_map(|(block, _)| block.corners).collect();
            if !corners.is_empty() {
                let [low, high] = bounds_of(&corners);
                bounds = [bounds[0].min(low), bounds[1].max(high)];
                break;
            }
        }
    }
    Ok(bounds)
}

fn surface(made: &Made, triangles: usize) -> Result<Surface, MadeError> {
    let mut cubes = cubes_of(made, triangles)?;
    let cell = cubes.side / SIDE as f32;
    let mut blocks = blocks_in(made, &mut cubes);
    let all = blocks.iter().map(|(block, _)| block.corners.len()).sum::<usize>();
    if all == 0 {
        return Err(MadeError::whole("the thing is too thin", "Make it thicker, or smaller."));
    }
    if all > forja_assets::MAX_VERTICES {
        return Err(too_large());
    }

    let mut first = 0;
    let mut starts = Vec::new();
    for (block, _) in &blocks {
        starts.push(first);
        first += block.corners.len() as u32;
    }
    let by_place: BTreeMap<_, _> =
        cubes.at.iter().enumerate().map(|(index, at)| (at.to_array(), index)).collect();
    let corner_of = |cell: IVec3| {
        let block = cell.div_euclid(IVec3::splat(SIDE));
        let index = *by_place.get(&block.to_array())?;
        let inside = index_in(cell.rem_euclid(IVec3::splat(SIDE)), SIDE);
        let corner = blocks[index].0.of_cell[inside];
        (corner != NOBODY).then(|| starts[index] + corner)
    };
    let mut indices = Vec::new();
    for (at, (block, _)) in cubes.at.iter().zip(&blocks) {
        for (inside, axis, starts_inside) in &block.crossed {
            let here = *at * SIDE + *inside;
            let (u, v) =
                ([IVec3::Y, IVec3::Z, IVec3::X][*axis], [IVec3::Z, IVec3::X, IVec3::Y][*axis]);
            let around = [here - u - v, here - v, here, here - u].map(corner_of);
            let [Some(a), Some(b), Some(c), Some(d)] = around else { continue };
            let turned = if *starts_inside { [a, b, c, d] } else { [d, c, b, a] };
            indices.push(turned);
        }
    }
    let corners: Vec<Vec3> = blocks.iter().flat_map(|it| it.0.corners.iter().copied()).collect();
    let normals: Vec<Vec3> = blocks.iter_mut().flat_map(|it| std::mem::take(&mut it.1)).collect();
    // The shorter way across each square, which bends less.
    let across = |a: u32, b: u32| corners[a as usize].distance_squared(corners[b as usize]);
    let indices: Vec<u32> = indices
        .into_iter()
        .flat_map(|[a, b, c, d]| {
            if across(a, c) <= across(b, d) { [a, b, c, a, c, d] } else { [a, b, d, b, c, d] }
        })
        .collect();
    Ok(Surface { corners, normals, indices, cell })
}

/// The surface as a model is drawn from far, so with fewer triangles where it is almost flat.
pub(crate) fn solid(made: &Made, drawn: usize) -> Result<Solid, MadeError> {
    /// Before those that are not needed go.
    const TRIANGLES: usize = 120_000;
    /// How far it may stay from the surface, in metres.
    const LOOSE: f32 = 0.015;
    /// The same as a share of its longest side.
    const LOOSE_SHARE: f32 = 0.005;
    let Surface { corners, indices, .. } = surface(made, TRIANGLES)?;
    let bounds = bounds_of(&corners);
    let vertex = |position: &Vec3| Vertex {
        position: *position,
        normal: Vec3::ZERO,
        uv: [0.0; 2],
        color: [0; 4],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    };
    let vertices = corners.iter().map(vertex).collect();
    let mesh = Mesh { vertices, indices, ..Mesh::default() };
    let ignored = Vec::new();
    let model = Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored };
    let largest = (bounds[1] - bounds[0]).max_element() * LOOSE_SHARE;
    let largest = largest.min(LOOSE);
    let mut number_of = vec![NOBODY; corners.len()];
    let (mut kept, mut simple) = (Vec::new(), Vec::new());
    for patches in model.patches() {
        let chosen = patches.choose(|step| step.mistake <= largest);
        let chosen = patches.patches.iter().zip(chosen).filter(|(_, is_chosen)| *is_chosen);
        for triangle in chosen.flat_map(|(patch, _)| patch.indices.as_chunks().0) {
            simple.push(triangle.map(|corner: u32| {
                let number = &mut number_of[corner as usize];
                if *number == NOBODY {
                    *number = kept.len() as u32;
                    kept.push(corners[corner as usize]);
                }
                *number
            }));
        }
    }
    // Smaller triangles reach a little farther, and what collides has to be as large as what is seen.
    let bounds = if drawn == TRIANGLES { bounds } else { bounds_with(made, drawn)? };
    Ok(Solid { bounds, corners: kept, triangles: simple })
}

fn bounds_of(corners: &[Vec3]) -> [Vec3; 2] {
    let empty = [Vec3::INFINITY, Vec3::NEG_INFINITY];
    corners.iter().fold(empty, |[low, high], it| [low.min(*it), high.max(*it)])
}

pub(crate) fn model(made: &Made, triangles: usize) -> Result<Model, MadeError> {
    let Surface { corners, normals, indices, cell } = surface(made, triangles)?;
    let [low, high] = bounds_of(&corners);
    let size = (high - low).max_element();

    let chunks: Vec<_> = corners.chunks(1024).zip(normals.chunks(1024)).collect();
    let around = [0.012, 0.03, 0.07].map(|it| {
        let step = f32::max(it * size, cell * 1.5);
        (step, made.near(EVERYWHERE, step * 0.5))
    });
    let vertices = in_parallel(&chunks, |chunk| {
        let (corners, normals) = *chunk;
        let open = openness(&around, corners, normals);
        let given: Vec<_> = normals.iter().copied().zip(open).collect();
        let looks = made.looks(corners, &given, cell);
        let vertex = |((at, (normal, open)), look): ((&Vec3, &(Vec3, f32)), crate::Look)| {
            let color = look.color.clamp(Vec3::ZERO, Vec3::ONE);
            let color = color * (color * (color * 0.305_306 + 0.682_171_1) + 0.012_522_878);
            let channel = |it: f32| (it.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16;
            let [r, g, b] = color.to_array().map(channel);
            Vertex {
                position: *at,
                normal: *normal,
                uv: [*open, look.roughness],
                color: [r, g, b, channel(look.metal)],
                bones: [0; 4],
                weights: [u16::MAX, 0, 0, 0],
            }
        };
        corners.iter().zip(&given).zip(looks).map(vertex).collect::<Vec<_>>()
    });
    let material = Material {
        made: Some(made.wgsl().into()),
        // The shader reads here how wide the triangles are.
        occlusion_strength: cell,
        ..Material::default()
    };
    let mesh = Mesh { vertices: vertices.concat(), indices, material, ..Mesh::default() };
    Ok(Model {
        meshes: vec![mesh],
        textures: Vec::new(),
        rig: None,
        bounds: [low, high],
        ignored: Vec::new(),
    })
}

fn too_large() -> MadeError {
    MadeError::whole(
        "the thing has too much surface for its size",
        "Make several smaller things, or one with fewer holes.",
    )
}
