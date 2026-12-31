//! The simple triangles of the models of the light copy, as `small_world.wgsl` reads them.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "their lists are made here"
)]

use std::collections::BTreeMap;

use forja_assets::{Alpha, Model, Patches, Vertex, corner_move};
use forja_schema::Heights;
use glam::{Mat4, Vec3};

use super::boxes::{Bounds, Node, boxes_around};
use super::sheets::{Corner, Sheet};

pub(super) const TRIANGLE_WORDS: usize = 16;

/// Triangles of a model, more or less.
const TRIANGLES: usize = 1_500;

/// Squares along a side of a ground.
const LAND: usize = 64;

/// A triangle as `small_world.wgsl` reads it.
pub(super) type Words = [[u8; 4]; TRIANGLE_WORDS];

/// The corners of a triangle and the number of its mesh.
pub(super) type Numbered = ([Vertex; 3], u32);

pub(super) type TriangleBytes = [u8; TRIANGLE_WORDS * 4];

pub(super) struct Bends {
    vertices: Vec<Vertex>,
    corners: Vec<[u32; 3]>,
    /// Its triangles at rest.
    words: Vec<Words>,
    nodes: Vec<Node>,
}

impl Bends {
    pub(super) fn new(corners: &[[Vertex; 3]], words: Vec<Words>, nodes: Vec<Node>) -> Self {
        let mut vertices = Vec::new();
        let mut known = BTreeMap::new();
        let mut number = |it: &Vertex| {
            let bits = [it.position, it.normal].map(|it| it.to_array().map(f32::to_bits));
            *known.entry((bits, it.bones, it.weights)).or_insert_with(|| {
                vertices.push(*it);
                vertices.len() as u32 - 1
            })
        };
        let corners = corners.iter().map(|it| it.each_ref().map(&mut number)).collect();
        Self { vertices, corners, words, nodes }
    }

    /// How many boxes or triangles it has, whatever is more.
    pub(super) fn most(&self) -> usize {
        self.nodes.len().max(self.words.len())
    }

    /// The boxes and the triangles with the corners where the bones put them. Each box is before those
    /// inside it.
    pub(super) fn moved(&self, pose: &[Mat4]) -> (Vec<Node>, Vec<TriangleBytes>) {
        let moved = self.vertices.iter().map(|it| {
            let (place, normal) = bent(it, Some(pose));
            (place, packed_direction(normal))
        });
        let moved: Vec<(Vec3, u32)> = moved.collect();
        let places = |it: &[u32; 3]| it.map(|it| moved[it as usize]);
        let words = self.corners.iter().zip(&self.words).map(|(corners, rest)| {
            let mut words = *rest;
            place_in(&mut words, places(corners));
            flat(words)
        });
        let words = words.collect();
        let mut nodes = self.nodes.clone();
        for index in (0..nodes.len()).rev() {
            let Node { first, count, .. } = nodes[index];
            let first = first as usize;
            nodes[index].bounds = if count == 0 {
                nodes[first].bounds.with(nodes[first + 1].bounds)
            } else {
                let corners = self.corners[first..first + count as usize].iter();
                Bounds::around(corners.flat_map(|it| places(it).map(|it| it.0)))
            };
        }
        (nodes, words)
    }
}

/// Writes one corner and the way to the others, and where each one looks.
fn place_in(words: &mut Words, corners: [(Vec3, u32); 3]) {
    let [a, b, c] = corners.map(|it| it.0);
    for (index, place) in [a, b - a, c - a].into_iter().enumerate() {
        let [x, y, z] = place.to_array().map(f32::to_bits);
        let row = [x, y, z, corners[index].1].map(u32::to_le_bytes);
        words[index * 4..index * 4 + 4].copy_from_slice(&row);
    }
}

fn flat(words: Words) -> TriangleBytes {
    let mut bytes = [0; TRIANGLE_WORDS * 4];
    bytes.copy_from_slice(words.as_flattened());
    bytes
}

/// Where a corner is and looks once its bones moved it.
pub(super) fn bent(corner: &Vertex, pose: Option<&[Mat4]>) -> (Vec3, Vec3) {
    let Some(pose) = pose else { return (corner.position, corner.normal) };
    let moved = corner_move(corner, pose);
    let normal = moved.transform_vector3(corner.normal);
    (moved.transform_point3(corner.position), normal.normalize_or(corner.normal))
}

/// One corner and the way to the others, where each one looks, its place in the texture, and the material. They come with
/// whether its texture stops at its edges.
pub(super) fn triangle_words(
    corners: &[[Vertex; 3]],
    materials: &[(u32, bool)],
    pose: Option<&[Mat4]>,
) -> Vec<Words> {
    let of = |(corners, &(material, stops)): (&[Vertex; 3], &(u32, bool))| {
        let mut words = Words::default();
        place_in(
            &mut words,
            corners.map(|it| {
                let (place, normal) = bent(&it, pose);
                (place, packed_direction(normal))
            }),
        );
        // Two whole turns say nothing, unless the texture stops at its edges, and small numbers keep more.
        let turns = |it: f32| if stops { 0.0 } else { (it / 2.0).floor() * 2.0 };
        let first = corners[0].uv.map(turns);
        let uv = corners.map(|it| [it.uv[0] - first[0], it.uv[1] - first[1]]);
        let [a, b, c] = uv.map(|[u, v]| u32::from(half(u)) | u32::from(half(v)) << 16);
        words[12..]
            .copy_from_slice(&[a, b, c, material | color_of(corners) << 16].map(u32::to_le_bytes));
        words
    };
    corners.iter().zip(materials).map(of).collect()
}

/// The colour that the corners give to a triangle, in 5, 6 and 5 bits of its square root.
fn color_of(corners: &[Vertex; 3]) -> u32 {
    let part = |channel: usize, most: f32| {
        let sum: f32 = corners.iter().map(|it| f32::from(it.color[channel])).sum();
        ((sum / 3.0 / f32::from(u16::MAX)).sqrt() * most).round() as u32
    };
    part(0, 31.0) | part(1, 63.0) << 5 | part(2, 31.0) << 11
}

/// A direction folded in a square, with 16 bits for each side, as `unpack2x16snorm` reads it.
fn packed_direction(normal: Vec3) -> u32 {
    let flat = normal / normal.abs().element_sum().max(1e-9);
    let sign = |it: f32| if it >= 0.0 { 1.0 } else { -1.0 };
    let [x, z] = if flat.y >= 0.0 {
        [flat.x, flat.z]
    } else {
        [(1.0 - flat.z.abs()) * sign(flat.x), (1.0 - flat.x.abs()) * sign(flat.z)]
    };
    let part = |it: f32| (it.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16;
    u32::from(part(x)) | u32::from(part(z)) << 16
}

/// The 16 bits of a number, towards zero.
fn half(number: f32) -> u16 {
    let bits = number.clamp(-60000.0, 60000.0).to_bits();
    let power = ((bits >> 23) & 0xFF).saturating_sub(112);
    let value = if power == 0 { 0 } else { power << 10 | (bits >> 13) & 0x3FF };
    ((bits >> 16) & 0x8000 | value) as u16
}

/// The simplest triangles that are about [`TRIANGLES`], each with the number of its mesh, and how far they may be
/// from the real ones, in metres of the model.
pub(super) fn simple_corners(model: &Model, patches: &[Patches]) -> (Vec<Numbered>, f32) {
    let chosen = |most: f32| -> Vec<Vec<bool>> {
        patches.iter().map(|it| it.choose(|step| step.mistake <= most)).collect()
    };
    let count = |most: f32| -> usize {
        let of = |(patches, chosen): (&Patches, Vec<bool>)| {
            let some = patches.patches.iter().zip(chosen).filter(|(_, it)| *it);
            some.map(|(patch, _)| patch.indices.len() / 3).sum::<usize>()
        };
        patches.iter().zip(chosen(most)).map(of).sum()
    };
    let mut mistakes: Vec<f32> =
        patches.iter().flat_map(|it| &it.steps).map(|it| it.mistake).collect();
    mistakes.push(0.0);
    mistakes.sort_by(f32::total_cmp);
    let at = mistakes.partition_point(|it| count(*it) > TRIANGLES).min(mistakes.len() - 1);
    let mut found = Vec::new();
    let chosen = chosen(mistakes[at]);
    for (index, ((mesh, patches), chosen)) in
        (0..).zip(model.meshes.iter().zip(patches).zip(chosen))
    {
        if mesh.material.alpha == Alpha::Blend {
            continue;
        }
        let corner = |it: u32| {
            let it = it as usize;
            let own = mesh.vertices.get(it);
            own.or_else(|| patches.added.get(it - mesh.vertices.len())).copied()
        };
        for (patch, _) in patches.patches.iter().zip(chosen).filter(|(_, it)| *it) {
            let triangles = patch.indices.as_chunks::<3>().0.iter();
            found
                .extend(triangles.filter_map(|[a, b, c]| {
                    Some(([corner(*a)?, corner(*b)?, corner(*c)?], index))
                }));
        }
    }
    (found, mistakes[at])
}

/// The same with about [`TRIANGLES`], where the patches had no simpler ones: the corners in each cell of a grid
/// become one, and what loses its shape goes away.
pub(super) fn simpler((corners, mut mistake): (Vec<Numbered>, f32)) -> (Vec<Numbered>, f32) {
    let Bounds(low, high) =
        Bounds::around(corners.iter().flat_map(|it| it.0.each_ref().map(|it| it.position)));
    let mut cell = (high - low).max_element() / 100.0;
    let mut found = corners.clone();
    while found.len() > TRIANGLES * 3 / 2 && cell > 0.0 {
        let mut firsts: BTreeMap<[i32; 3], Vertex> = BTreeMap::new();
        let of = |it: &Vertex| ((it.position - low) / cell).floor().as_ivec3().to_array();
        found = Vec::with_capacity(found.len());
        for (corners, mesh) in &corners {
            let [a, b, c] = corners.each_ref().map(of);
            let joined = corners.map(|it| {
                let first = firsts.entry(of(&it)).or_insert(it);
                Vertex { uv: it.uv, ..*first }
            });
            if a != b && b != c && c != a {
                found.push((joined, *mesh));
            }
        }
        // In a cell, two corners may be as far as its diagonal.
        mistake = cell * 1.8;
        // A surface has a quarter of the triangles in cells of twice the size.
        cell *= (found.len() as f32 / TRIANGLES as f32).sqrt().clamp(1.1, 4.0);
    }
    (found, mistake)
}

pub(super) fn land_corners(heights: &Heights, [low, high]: [Vec3; 2]) -> Vec<Numbered> {
    let corner = |column: usize, row: usize| {
        let part = Vec3::new(column as f32, 0.0, row as f32) / LAND as f32;
        // Outside of the last ones there is no height.
        let inside = (part - 0.5) * 0.9999;
        let [height, across, down] = heights.under(inside.x, inside.z).unwrap_or_default();
        let size = high - low;
        let place = (Vec3::new(part.x, 0.0, part.z) - 0.5) * size;
        let slope = Vec3::new(across / size.x, 0.0, down / size.z) * size.y;
        Vertex {
            position: Vec3::new(place.x, height * size.y, place.z),
            normal: (Vec3::Y - slope).normalize_or(Vec3::Y),
            uv: [part.x, part.z],
            color: [u16::MAX; 4],
            bones: [0; 4],
            weights: [u16::MAX, 0, 0, 0],
        }
    };
    let squares = (0..LAND * LAND).map(|it| (it % LAND, it / LAND));
    let both = squares.flat_map(|(x, z)| {
        let [a, b, c, d] = [corner(x, z), corner(x + 1, z), corner(x, z + 1), corner(x + 1, z + 1)];
        [([a, c, b], 0), ([b, c, d], 0)]
    });
    both.collect()
}

/// The boxes and the triangles of a sheet.
pub(super) fn sheet_words(sheet: &Sheet, material: u32) -> (Vec<Node>, Vec<TriangleBytes>) {
    let bounds = |it: &[Corner; 3]| Bounds::around(it.map(|it| it.0));
    let bounds: Vec<Bounds> = sheet.triangles.iter().map(bounds).collect();
    let (boxes, order) = boxes_around(&bounds);
    let words = order.iter().map(|it| {
        let mut words = Words::default();
        let corners = sheet.triangles[*it as usize];
        place_in(&mut words, corners.map(|(place, normal)| (place, packed_direction(normal))));
        words[15] = (material | 0xFFFF << 16).to_le_bytes();
        flat(words)
    });
    (boxes, words.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(side: usize) -> Vec<([Vertex; 3], u32)> {
        let corner = |x: usize, z: usize| Vertex {
            position: Vec3::new(x as f32, 0.0, z as f32) / side as f32,
            normal: Vec3::Y,
            uv: [0.0; 2],
            color: [u16::MAX, 0, u16::MAX / 4, u16::MAX],
            bones: [0; 4],
            weights: [u16::MAX, 0, 0, 0],
        };
        let squares = (0..side * side).map(|it| (it % side, it / side));
        let both = squares.flat_map(|(x, z)| {
            let [a, b, c] = [corner(x, z), corner(x + 1, z), corner(x, z + 1)];
            [([a, c, b], 0), ([b, c, corner(x + 1, z + 1)], 0)]
        });
        both.collect()
    }

    #[test]
    fn a_model_that_nobody_could_make_simpler_gets_few_triangles_and_keeps_its_size() {
        let [few, many] = [10, 100].map(|it| simpler((sheet(it), 0.0)).0);
        assert_eq!(few.len(), 200);
        assert!((TRIANGLES / 3..=TRIANGLES * 3 / 2).contains(&many.len()), "{}", many.len());
        let around = Bounds::around(many.iter().flat_map(|it| it.0.map(|it| it.position)));
        assert!(around.0.max_element() < 0.05 && around.1.x > 0.9 && around.1.z > 0.9);
    }

    #[test]
    fn what_bends_goes_with_its_bones() {
        let corners: Vec<[Vertex; 3]> = sheet(4).into_iter().map(|it| it.0).collect();
        let bounds: Vec<Bounds> =
            corners.iter().map(|it| Bounds::around(it.map(|it| it.position))).collect();
        let (nodes, order) = boxes_around(&bounds);
        let corners: Vec<_> = order.iter().map(|it| corners[*it as usize]).collect();
        let words = triangle_words(&corners, &vec![(0, false); corners.len()], None);
        let bends = Bends::new(&corners, words, nodes);
        assert_eq!(bends.vertices.len(), 25);
        let (nodes, moved) = bends.moved(&[Mat4::from_translation(Vec3::Y * 2.0)]);
        assert_eq!((nodes[0].bounds.0.y, nodes[0].bounds.1), (2.0, Vec3::new(1.0, 2.0, 1.0)));
        assert_eq!(moved[0][4..8], 2.0_f32.to_le_bytes());
    }

    #[test]
    fn a_triangle_keeps_the_colour_of_its_corners() {
        assert_eq!(color_of(&sheet(1)[0].0), 31 | 15 << 11);
    }
}
