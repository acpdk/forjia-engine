//! The other shapes that a mesh may take, such as a smile or closed eyes: glTF's morph targets.

use glam::{Mat3, Mat4, Vec3};
use gltf::{Node, Primitive};

use crate::accessor::read_floats;
use crate::rig::Shape;
use crate::source::Source;
use crate::tree::plain_name;
use crate::{AssetError, Mesh, Vertex};

/// Most shapes of one model, counting those of each part.
pub(crate) const MAX_SHAPES: usize = 1_024;
/// Most corners that all the shapes of a model move.
pub(crate) const MAX_SHIFTS: usize = 4_000_000;
/// Longest text next to a mesh that is read to find names. Many parts may share it.
const MAX_EXTRAS: usize = 128 * 1024;
/// A corner that moves less than this share of the largest coordinate of its part stays where it is.
const LEAST_MOVE: f32 = 1e-6;
/// A normal that changes less than this stays as it is.
const LEAST_TURN: f32 = 1e-3;

/// How far a shape takes a corner when all of it is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    /// Place in [`Mesh::vertices`].
    pub corner: u32,
    /// Place in [`Rig::weights`](crate::Rig::weights).
    pub shape: u16,
    /// What it adds to its position.
    pub position: Vec3,
    /// What it adds to its normal.
    pub normal: Vec3,
}

/// Where the corners of a part go in one of its shapes, as the file has them.
pub(crate) struct Target {
    shape: u16,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
}

/// The corners of a mesh in the file: where each came from and how it was put in its place.
pub(crate) struct Origin<'a> {
    pub(crate) corners: &'a [u32],
    pub(crate) place: Mat4,
    /// What turned its normals. Nothing when the file has none, and each triangle has its own.
    pub(crate) turn: Option<Mat3>,
}

/// The shapes of the mesh of `node`. Those without a name take a number, from `first`.
pub(crate) fn shapes_of(node: &Node<'_>, first: usize) -> Result<Vec<Shape>, AssetError> {
    let Some(mesh) = node.mesh() else { return Ok(Vec::new()) };
    let count = mesh.primitives().map(|it| it.morph_targets().len()).max().unwrap_or_default();
    if count == 0 {
        return Ok(Vec::new());
    }
    if count > MAX_SHAPES {
        return Err(too_many_shapes());
    }
    let extras = mesh.extras().as_ref().map(|extras| extras.get());
    let extras = extras.filter(|extras| extras.len() <= MAX_EXTRAS);
    let names = extras.map(names_in).unwrap_or_default();
    let weights = node.weights().or_else(|| mesh.weights()).unwrap_or_default();
    let shape = |index: usize| {
        let name = names.get(index).map(|name| split_humps(name)).unwrap_or_default();
        let number = first.saturating_add(index).saturating_add(1);
        Shape {
            name: if name.is_empty() { format!("shape_{number}") } else { name },
            rest: weights.get(index).copied().unwrap_or_default().clamp(-1.0, 1.0),
        }
    };
    Ok((0..count).map(shape).collect())
}

/// What exporters write as `{"targetNames": [...]}` next to a mesh.
fn names_in(extras: &str) -> Vec<String> {
    let extras: Option<gltf::json::Value> = gltf::json::deserialize::from_str(extras).ok();
    let names = extras.as_ref().and_then(|it| it.get("targetNames")?.as_array());
    let names = names.into_iter().flatten().map(|name| name.as_str().unwrap_or_default());
    names.take(MAX_SHAPES).map(str::to_string).collect()
}

/// `jawOpen` is `jaw_open`.
fn split_humps(name: &str) -> String {
    let mut split = String::new();
    let mut was_small = false;
    for character in name.chars() {
        if was_small && character.is_ascii_uppercase() {
            split.push('_');
        }
        was_small = character.is_ascii_lowercase() || character.is_ascii_digit();
        split.push(character);
    }
    plain_name(&split)
}

/// Reads the shapes of a part of `count` corners. The first has the number `first`.
pub(crate) fn read_targets(
    source: &Source,
    primitive: &Primitive<'_>,
    first: usize,
    count: usize,
) -> Result<Vec<Target>, AssetError> {
    let mut targets = Vec::new();
    for (index, target) in primitive.morph_targets().enumerate() {
        let read = |accessor: Option<gltf::Accessor<'_>>| {
            accessor.map(|it| read_floats::<3>(source, &it, count)).transpose()
        };
        targets.push(Target {
            shape: u16::try_from(first.saturating_add(index)).map_err(|_| too_many_shapes())?,
            positions: read(target.positions())?.unwrap_or_default(),
            normals: read(target.normals())?.unwrap_or_default(),
        });
    }
    Ok(targets)
}

/// How far `targets` take each of `vertices`, in the order of their corners.
pub(crate) fn shifts(targets: &[Target], origin: &Origin<'_>, vertices: &[Vertex]) -> Vec<Shift> {
    let largest = vertices.iter().map(|it| it.position.abs().max_element()).fold(0.0, f32::max);
    let moved_by = |target: &Target, corner: u32| -> Vec3 {
        let shift = target.positions.get(corner as usize).copied().unwrap_or_default();
        origin.place.transform_vector3(shift.into())
    };
    let turns = origin.turn.map(|turn| (turn, turn.inverse()));
    let mut found = Vec::new();
    for (place, (corner, vertex)) in (0_u32..).zip(origin.corners.iter().zip(vertices)) {
        for target in targets {
            let position = moved_by(target, *corner);
            let normal = if let Some((turn, back)) = turns {
                let shift = target.normals.get(*corner as usize).copied().unwrap_or_default();
                let own = back.mul_vec3(vertex.normal).normalize_or_zero();
                let whole = turn.mul_vec3(own + Vec3::from(shift));
                whole.try_normalize().map_or(Vec3::ZERO, |it| it - vertex.normal)
            } else {
                let start = (place / 3).saturating_mul(3) as usize;
                let triangle = start..start.saturating_add(3);
                let corners = origin.corners.get(triangle.clone()).unwrap_or_default();
                let points = vertices.get(triangle).unwrap_or_default().iter().zip(corners);
                let points: Vec<_> =
                    points.map(|(it, corner)| it.position + moved_by(target, *corner)).collect();
                facing(&points).map_or(Vec3::ZERO, |it| it - vertex.normal)
            };
            let moves = position.abs().max_element() > largest * LEAST_MOVE;
            if moves || normal.abs().max_element() > LEAST_TURN {
                found.push(Shift { corner: place, shape: target.shape, position, normal });
            }
        }
    }
    found
}

/// Where a triangle looks; nothing when it has no size.
pub(crate) fn facing(corners: &[Vec3]) -> Option<Vec3> {
    let [a, b, c] = corners else { return None };
    (b - a).cross(c - a).try_normalize()
}

impl Mesh {
    /// Its corners with as much of each shape as `weights` says, before any bone moves them.
    pub fn shaped(&self, weights: &[f32]) -> Vec<Vertex> {
        let mut vertices = self.vertices.clone();
        if weights.iter().all(|weight| *weight == 0.0) {
            return vertices;
        }
        for shift in &self.shifts {
            let weight = weights.get(usize::from(shift.shape)).copied().unwrap_or_default();
            if let Some(vertex) = vertices.get_mut(shift.corner as usize) {
                vertex.position += shift.position * weight;
                vertex.normal += shift.normal * weight;
            }
        }
        for vertex in &mut vertices {
            vertex.normal = vertex.normal.normalize_or(Vec3::Y);
        }
        vertices
    }
}

pub(crate) fn too_many_shapes() -> AssetError {
    AssetError::new(
        format!("the model has more than {MAX_SHAPES} shapes or they move too many corners"),
        "Export only the shape keys that the game uses.",
    )
}
