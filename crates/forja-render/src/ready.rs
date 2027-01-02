//! What the processor does with a model before the graphics card takes it. It needs no graphics card, so
//! another thread than the one that draws does it while the game goes on.

use std::collections::BTreeMap;
use std::sync::Arc;

use forja_assets::{Alpha, Field, Mesh, Model, Patches, Rig, Vertex};

use crate::clusters::Clusters;
use crate::detail::Detail;
use crate::models::BYTES_PER_VERTEX;

/// Numbers that a shift takes in `place.wgsl`.
const SHIFT_NUMBERS: usize = 5;

/// What needs a pipeline of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Look {
    pub(crate) is_see_through: bool,
    pub(crate) is_double_sided: bool,
    pub(crate) has_bones: bool,
}

impl Look {
    /// That of everything that broke.
    pub(crate) const OF_PIECES: Self =
        Self { is_see_through: false, is_double_sided: false, has_bones: true };
}

/// A model as the graphics card takes it.
#[derive(Debug)]
pub(crate) struct ReadyModel {
    pub(crate) parts: Vec<ReadyPart>,
    /// Nothing when nobody asked for it or light goes through it.
    pub(crate) field: Option<Field>,
    /// Those of each part, only for the light copy of the scene that `mirrors` needs.
    pub(crate) patches: Vec<Patches>,
}

/// The triangles of one material, in bytes.
#[derive(Debug)]
pub(crate) struct ReadyPart {
    pub(crate) look: Look,
    /// The corners that its mesh does not have, which go after those.
    added: Vec<Vertex>,
    /// What the shapes of the model do to its corners.
    pub(crate) shifts: Vec<u8>,
    pub(crate) indices: Vec<u8>,
    pub(crate) detail: Arc<Detail>,
    /// In what has no bones and is not seen through.
    pub(crate) clusters: Option<Clusters>,
}

impl ReadyModel {
    pub(crate) fn new(
        model: &Model,
        (patches, field): (Vec<Patches>, Option<Field>),
        has_mirrors: bool,
    ) -> Self {
        let bones = model.rig.as_ref().map(Rig::bones);
        let at_rest = model.rig.as_ref().map(|rig| rig.weights(&[], &BTreeMap::new()));
        let at_rest = at_rest.unwrap_or_default();
        let kept = if has_mirrors { patches.clone() } else { Vec::new() };
        let parts = model.meshes.iter().zip(patches);
        let parts = parts.map(|(mesh, patches)| ReadyPart::new(mesh, patches, (bones, &at_rest)));
        Self { parts: parts.collect(), field, patches: kept }
    }
}

impl ReadyPart {
    /// The corners of `mesh` as the graphics card takes them, and the bones that each one follows in a model
    /// that has them. They are quick to make and large, so they are made when they are sent.
    pub(crate) fn corners(&self, mesh: &Mesh) -> (Vec<u8>, Option<Vec<u8>>) {
        let corners = mesh.vertices.iter().chain(&self.added);
        let count = mesh.vertices.len().saturating_add(self.added.len());
        let mut vertices = Vec::with_capacity(count.saturating_mul(BYTES_PER_VERTEX as usize));
        for vertex in corners.clone() {
            for point in [vertex.position, vertex.normal] {
                vertices.extend_from_slice(point.to_array().map(f32::to_le_bytes).as_flattened());
            }
            vertices.extend_from_slice(vertex.uv.map(f32::to_le_bytes).as_flattened());
            vertices.extend_from_slice(vertex.color.map(u16::to_le_bytes).as_flattened());
        }
        let holds = corners.flat_map(|it| it.bones.into_iter().chain(it.weights));
        let holds = self.look.has_bones.then(|| holds.flat_map(u16::to_le_bytes).collect());
        (vertices, holds)
    }

    pub(crate) fn new(
        mesh: &Mesh,
        mut patches: Patches,
        (bones, at_rest): (Option<usize>, &[f32]),
    ) -> Self {
        // Its parts are looked for where its shapes at rest have them.
        let added = std::mem::take(&mut patches.added);
        let shaped = if !mesh.shifts.is_empty() {
            Some(mesh.shaped(at_rest))
        } else {
            (!added.is_empty()).then(|| [&mesh.vertices[..], &added].concat())
        };
        let shaped = shaped.map(|vertices| Mesh { vertices, ..Mesh::default() });
        let is_see_through = mesh.material.alpha == Alpha::Blend;
        let is_still = bones.is_none() && mesh.shifts.is_empty();
        let mut clusters = (is_still && !is_see_through).then(Clusters::default);
        let of_parts = shaped.as_ref().unwrap_or(mesh);
        let (detail, indices) = Detail::new(of_parts, patches, clusters.as_mut());
        clusters.iter_mut().for_each(Clusters::sort);
        let is_double_sided = mesh.material.double_sided;
        Self {
            look: Look { is_see_through, is_double_sided, has_bones: bones.is_some() },
            added,
            shifts: shift_bytes(mesh, bones.unwrap_or_default()),
            indices,
            detail: Arc::new(detail),
            clusters,
        }
    }
}

/// What the shapes do to the corners of `mesh`, as `place.wgsl` reads it.
fn shift_bytes(mesh: &Mesh, bones: usize) -> Vec<u8> {
    if mesh.shifts.is_empty() {
        return 0_u32.to_le_bytes().to_vec();
    }
    let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
    // One start for each corner and the end of the last one, after the number of bones.
    let mut at = mesh.vertices.len().saturating_add(2);
    let mut numbers = vec![number(bones), number(at)];
    let mut shifts = mesh.shifts.iter().peekable();
    let mut list = Vec::with_capacity(mesh.shifts.len().saturating_mul(SHIFT_NUMBERS));
    for (corner, _) in (0_u32..).zip(&mesh.vertices) {
        while let Some(shift) = shifts.next_if(|shift| shift.corner == corner) {
            list.extend(shift.position.to_array().map(f32::to_bits));
            // The change of a normal is not longer than 2.
            let [x, y, z] = (shift.normal / 2.0).to_array().map(|it| {
                let [low, high] = ((it * f32::from(i16::MAX)).round() as i16).to_le_bytes();
                [low, high]
            });
            let shape = shift.shape.to_le_bytes();
            list.extend([[x, y], [z, shape]].map(|it| u32::from_le_bytes(join(it))));
            at = at.saturating_add(SHIFT_NUMBERS);
        }
        numbers.push(number(at));
    }
    numbers.iter().chain(&list).flat_map(|number| number.to_le_bytes()).collect()
}

fn join([[a, b], [c, d]]: [[u8; 2]; 2]) -> [u8; 4] {
    [a, b, c, d]
}
