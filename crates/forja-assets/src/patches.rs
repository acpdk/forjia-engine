//! The detail of each part of a model, so that a large one is only fine where it is seen from near.
//!
//! A mesh is cut into parts, and each part gets half its triangles while the corners it has in common
//! with others stay. Then the result is cut again, along other lines, so that the corners that
//! stayed can go. A patch is what one part made and a later one took, and is drawn when what is
//! wrong in the first is not seen and what is wrong in the second is. No holes open, because both
//! sides of a line are made or taken at the same time. It is the Batched Multi Triangulation of
//! Paolo Cignoni and others.
// Each list has one entry for each corner, place or triangle, and the numbers that go around come
// from them.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;

use glam::Vec3;

use crate::detail::Work;
use crate::layers::{Bits, Layers};
use crate::rig::place_corner;
use crate::{Mesh, Model, Rig, Vertex};

/// Most triangles of a part, more or less.
const PART: usize = 8_192;
/// Where the lines go in one level after another, as a share of what is cut.
const CUTS: [f32; 3] = [0.5, 0.38, 0.62];
/// Largest mistake of a step, as a share of the size of the model.
const LARGEST_MISTAKE: f32 = 0.1;
/// Halving a mesh more times leaves nothing.
const MOST_LEVELS: usize = 32;
/// Levels that take away less than this share of the triangles are not worth their memory.
const WORTH_KEEPING: f32 = 0.9;

/// The triangles of a mesh with every detail it may be drawn with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patches {
    /// The patches to choose from.
    pub patches: Vec<Patch>,
    /// What each patch may be made or replaced by.
    pub steps: Vec<Step>,
}

/// Some triangles that are drawn together or not at all.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    /// As [`Mesh::indices`], for the same corners.
    pub indices: Vec<u32>,
    /// The step that made it, or nothing when it is of the mesh itself.
    pub made_by: Option<usize>,
    /// The step that takes its place with fewer triangles, or nothing when there is none.
    pub replaced_by: Option<usize>,
}

/// A part of a mesh that was left with fewer triangles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    /// Middle of a ball around the part.
    pub middle: Vec3,
    /// Radius of that ball.
    pub radius: f32,
    /// How far from its place its surface or its texture may be, in metres of the model.
    pub mistake: f32,
}

impl Model {
    /// The patches of each mesh.
    pub fn patches(&self) -> Vec<Patches> {
        let at_rest = self.rig.as_ref().map(|rig| at_rest(&self.meshes, rig));
        let meshes = at_rest.as_deref().unwrap_or(&self.meshes);
        let layers = Layers::new(meshes, self.bounds);
        let [low, high] = self.bounds;
        let largest = low.distance(high) * LARGEST_MISTAKE;
        let meshes = meshes.iter().zip(&layers.gaps);
        meshes.map(|(mesh, gaps)| patches(mesh, (&layers.shared, gaps), largest)).collect()
    }
}

/// The meshes with their corners where the bones put them, in metres of the model. Before that they
/// may be in any measure.
fn at_rest(meshes: &[Mesh], rig: &Rig) -> Vec<Mesh> {
    let bones = rig.pose(&[]);
    let weights = rig.weights(&[], &BTreeMap::new());
    let shaped = |mesh: &Mesh| Mesh {
        vertices: mesh.shaped(&weights),
        indices: mesh.indices.clone(),
        material: mesh.material.clone(),
        shifts: Vec::new(),
    };
    let mut meshes: Vec<Mesh> = meshes.iter().map(shaped).collect();
    for vertex in meshes.iter_mut().flat_map(|mesh| &mut mesh.vertices) {
        let position = place_corner(vertex, &bones);
        let tip = Vertex { position: vertex.position + vertex.normal, ..*vertex };
        let normal = (place_corner(&tip, &bones) - position).normalize_or(vertex.normal);
        (vertex.position, vertex.normal) = (position, normal);
    }
    meshes
}

/// A triangle and the step that made it.
#[derive(Clone, Copy)]
struct Triangle {
    corners: [u32; 3],
    made_by: Option<usize>,
}

fn patches(mesh: &Mesh, (shared, gaps): (&[Bits], &[f32]), largest: f32) -> Patches {
    let vertices = &mesh.vertices[..];
    let whole = mesh.indices.as_chunks::<3>().0.iter();
    let mut triangles: Vec<_> =
        whole.map(|corners| Triangle { corners: *corners, made_by: None }).collect();
    let mut found = Patches::default();
    let mut state = Work::new(mesh, gaps, shared);
    let middle_of = |triangle: &Triangle| {
        let [a, b, c] = triangle.corners.map(|corner| vertices[corner as usize].position);
        (a + b + c) / 3.0
    };
    for level in 0..MOST_LEVELS {
        let before = triangles.len();
        let mut parts = Vec::new();
        cut(
            &mut triangles,
            before.div_ceil(PART),
            CUTS[level % CUTS.len()],
            &middle_of,
            &mut parts,
        );
        let on_line = on_lines(&parts, &state.place_of, state.points.len());
        let halved = in_threads(&parts, |part| {
            let corners: Vec<[u32; 3]> = part.iter().map(|it| it.corners).collect();
            state.halve(&corners, &on_line, largest)
        });
        let mut next = Vec::with_capacity(before);
        for (part, halved) in parts.iter().zip(halved) {
            let Some(halved) = halved else {
                next.extend_from_slice(part);
                continue;
            };
            let step = found.take(part, vertices, halved.mistake);
            let made = halved.triangles.iter();
            next.extend(made.map(|it| Triangle { corners: *it, made_by: Some(step) }));
            state.keep(&halved);
        }
        let is_worth = (next.len() as f32) < before as f32 * WORTH_KEEPING;
        triangles = next;
        if !is_worth {
            break;
        }
    }
    found.add(&triangles, None);
    found
}

impl Patches {
    /// Which patches together are the whole mesh, once and without holes: the simplest ones made by
    /// steps that are `good_enough`.
    pub fn choose(&self, good_enough: impl Fn(&Step) -> bool) -> Vec<bool> {
        let mut are_good: Vec<bool> = self.steps.iter().map(good_enough).collect();
        let is_good = |step: Option<usize>, are_good: &[bool]| {
            step.is_none_or(|step| are_good.get(step).copied().unwrap_or(false))
        };
        // A step is only good if those before it are. They come first, also here.
        for patch in &self.patches {
            if let Some(step) = patch.replaced_by
                && !is_good(patch.made_by, &are_good)
                && let Some(good) = are_good.get_mut(step)
            {
                *good = false;
            }
        }
        let is_drawn = |patch: &Patch| {
            is_good(patch.made_by, &are_good)
                && !patch.replaced_by.is_some_and(|step| is_good(Some(step), &are_good))
        };
        self.patches.iter().map(is_drawn).collect()
    }

    /// Adds the patches that a new step replaces.
    fn take(&mut self, part: &[Triangle], vertices: &[Vertex], mistake: f32) -> usize {
        let corners = part.iter().flat_map(|it| it.corners);
        let points = corners.map(|corner| vertices[corner as usize].position);
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for point in points.clone() {
            (low, high) = (low.min(point), high.max(point));
        }
        let middle = low.midpoint(high);
        let mut radius = points.map(|it| it.distance(middle)).fold(0.0, f32::max);
        let mut mistake = mistake;
        // Around the balls of the steps before, and with their mistakes: then none of them can be
        // seen to be wrong when this one is not.
        let mut last = None;
        for step in part.iter().filter_map(|it| it.made_by) {
            if last != Some(step) {
                last = Some(step);
                let before = self.steps[step];
                radius = radius.max(middle.distance(before.middle) + before.radius);
                mistake = mistake.max(before.mistake);
            }
        }
        // The last digit may be lost on the way.
        radius *= 1.0 + 4.0 * f32::EPSILON;
        self.steps.push(Step { middle, radius, mistake });
        let step = self.steps.len() - 1;
        self.add(part, Some(step));
        step
    }

    fn add(&mut self, triangles: &[Triangle], replaced_by: Option<usize>) {
        let mut by_step: BTreeMap<Option<usize>, Vec<u32>> = BTreeMap::new();
        for triangle in triangles {
            by_step.entry(triangle.made_by).or_default().extend(triangle.corners);
        }
        let patches = by_step.into_iter();
        self.patches.extend(patches.map(|(made_by, indices)| Patch {
            indices,
            made_by,
            replaced_by,
        }));
    }
}

/// Cuts `triangles` in `count` parts, always across the longest side.
fn cut<'a>(
    triangles: &'a mut [Triangle],
    count: usize,
    share: f32,
    middle_of: &impl Fn(&Triangle) -> Vec3,
    parts: &mut Vec<&'a [Triangle]>,
) {
    if count <= 1 || triangles.len() < 2 {
        parts.push(triangles);
        return;
    }
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for middle in triangles.iter().map(middle_of) {
        (low, high) = (low.min(middle), high.max(middle));
    }
    let axis = (high - low).max_position();
    let at = (triangles.len() as f32 * share) as usize;
    let at = at.clamp(1, triangles.len() - 1);
    triangles.select_nth_unstable_by(at, |a, b| {
        middle_of(a)[axis].total_cmp(&middle_of(b)[axis]).then(a.corners.cmp(&b.corners))
    });
    let (left, right) = triangles.split_at_mut(at);
    let first = ((count as f32 * share).round() as usize).clamp(1, count - 1);
    cut(left, first, share, middle_of, parts);
    cut(right, count - first, share, middle_of, parts);
}

/// The places that several parts have.
fn on_lines(parts: &[&[Triangle]], place_of: &[u32], places: usize) -> Vec<bool> {
    let mut part_of = vec![usize::MAX; places];
    let mut found = vec![false; places];
    for (index, part) in parts.iter().enumerate() {
        for corner in part.iter().flat_map(|it| it.corners) {
            let place = place_of[corner as usize] as usize;
            found[place] |= part_of[place] != usize::MAX && part_of[place] != index;
            part_of[place] = index;
        }
    }
    found
}

/// Does `work` for each part, in as many threads as there are processors.
pub(crate) fn in_threads<T: Sync, R: Send>(
    parts: &[T],
    work: impl Fn(&T) -> Option<R> + Sync,
) -> Vec<Option<R>> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(parts.len());
    let work = |first: usize| -> Vec<_> {
        parts
            .iter()
            .enumerate()
            .skip(first)
            .step_by(threads)
            .map(|(at, it)| (at, work(it)))
            .collect()
    };
    let mut found: Vec<Option<R>> = parts.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let work = &work;
        let others: Vec<_> = (1..threads).map(|it| scope.spawn(move || work(it))).collect();
        let mine = work(0);
        // What a thread could not do stays whole, which is only slower.
        let others = others.into_iter().flat_map(|it| it.join().unwrap_or_default());
        for (at, result) in mine.into_iter().chain(others) {
            found[at] = result;
        }
    });
    found
}
