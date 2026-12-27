use std::collections::BTreeMap;

use glam::{Mat3, Mat4, Vec3};
use gltf::accessor::Dimensions;
use gltf::mesh::Mode;
use gltf::{Accessor, Node, Primitive, Semantic};

use crate::accessor::{read_floats, read_indices};
use crate::material;
use crate::source::Source;
use crate::{AssetError, MAX_TRIANGLES, MAX_VERTICES, Mesh, Vertex};

/// Largest coordinate of a model, before it is scaled to its entity.
const MAX_COORDINATE: f32 = 1e9;

/// Most corners read from the file. Several parts may share a list and use a little of it each.
const MAX_READ_VERTICES: usize = 20_000_000;
/// Smallest longest side of a model, before it is scaled to its entity.
const MIN_SIZE: f32 = 1e-6;
/// Most materials of one model. Each one is drawn apart.
const MAX_MATERIALS: usize = 256;

/// Every triangle of the file, in its place and by material.
pub(crate) struct Geometry {
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) bounds: [Vec3; 2],
    pub(crate) has_morphs: bool,
    pub(crate) has_lines: bool,
}

/// Collects the triangles of each material while the parts of the file are visited.
struct Builder<'a> {
    source: &'a Source,
    meshes: BTreeMap<Option<usize>, Mesh>,
    /// Corners read, also those that no triangle uses.
    read: usize,
    vertices: usize,
    triangles: usize,
    has_morphs: bool,
    has_lines: bool,
}

impl Geometry {
    pub(crate) fn read(source: &Source) -> Result<Self, AssetError> {
        let document = &source.document;
        let mut builder = Builder {
            source,
            meshes: BTreeMap::new(),
            read: 0,
            vertices: 0,
            triangles: 0,
            has_morphs: false,
            has_lines: false,
        };
        let scene = document.default_scene().or_else(|| document.scenes().next());
        let mut waiting: Vec<(Node<'_>, Mat4)> = scene
            .iter()
            .flat_map(|scene| scene.nodes())
            .map(|node| (node, Mat4::IDENTITY))
            .collect();
        let mut is_visited = vec![false; document.nodes().len()];
        while let Some((node, parent)) = waiting.pop() {
            // A part belongs to one other at most, so a second visit may never end.
            match is_visited.get_mut(node.index()) {
                Some(is_visited) if !*is_visited => *is_visited = true,
                _ => return Err(AssetError::broken("a part is in two places")),
            }
            let place = parent.mul_mat4(&Mat4::from_cols_array_2d(&node.transform().matrix()));
            waiting.extend(node.children().map(|child| (child, place)));
            // The bones place a mesh that has them, not the node it is in.
            let place = if node.skin().is_some() { Mat4::IDENTITY } else { place };
            for primitive in node.mesh().iter().flat_map(gltf::Mesh::primitives) {
                builder.add(&primitive, place)?;
            }
        }
        builder.finish()
    }
}

impl Builder<'_> {
    fn add(&mut self, primitive: &Primitive<'_>, place: Mat4) -> Result<(), AssetError> {
        self.has_morphs |= primitive.morph_targets().len() > 0;
        // Even an empty part takes time, so each one counts as a triangle.
        self.count(0, 3)?;
        if matches!(primitive.mode(), Mode::TriangleStrip | Mode::TriangleFan) {
            return Err(AssetError::new(
                "the model shares the sides of its triangles in strips or fans",
                "Export it as plain triangles.",
            ));
        }
        let is_surface = primitive.mode() == Mode::Triangles;
        let Some(positions) = primitive.get(&Semantic::Positions).filter(|_| is_surface) else {
            self.has_lines |= !is_surface;
            return Ok(());
        };
        let corners = primitive.indices().map_or(positions.count(), |indices| indices.count());
        self.read = self.read.saturating_add(positions.count());
        if positions.count() > MAX_VERTICES || self.read > MAX_READ_VERTICES {
            return Err(too_large());
        }
        self.count(0, corners)?;
        let material = primitive.material();
        let mesh = match self.meshes.entry(material.index()) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let material = material::read(&material)?;
                entry.insert(Mesh { material, ..Mesh::default() })
            }
        };
        let (vertices, indices) = read_primitive(self.source, primitive, place)?;
        let start = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
        let added = vertices.len();
        mesh.vertices.extend(vertices);
        mesh.indices.extend(indices.iter().map(|index| index.saturating_add(start)));
        if self.meshes.len() > MAX_MATERIALS {
            return Err(AssetError::new(
                format!("the model uses more than {MAX_MATERIALS} materials"),
                "Join the ones that look the same.",
            ));
        }
        self.count(added, 0)
    }

    /// Checks the limits before any memory is used; a part can be repeated many times.
    fn count(&mut self, vertices: usize, corners: usize) -> Result<(), AssetError> {
        self.vertices = self.vertices.saturating_add(vertices);
        self.triangles = self.triangles.saturating_add(corners / 3);
        let is_small = self.vertices <= MAX_VERTICES && self.triangles <= MAX_TRIANGLES;
        if is_small { Ok(()) } else { Err(too_large()) }
    }

    fn finish(self) -> Result<Geometry, AssetError> {
        let meshes = self.meshes.into_values();
        let meshes: Vec<Mesh> = meshes.filter(|mesh| !mesh.indices.is_empty()).collect();
        let positions = || meshes.iter().flat_map(|mesh| &mesh.vertices).map(|it| it.position);
        let low = positions().fold(Vec3::INFINITY, Vec3::min);
        let high = positions().fold(Vec3::NEG_INFINITY, Vec3::max);
        if meshes.is_empty() {
            return Err(AssetError::new(
                "the model has no triangles",
                "Export the meshes, with their modifiers applied.",
            ));
        }
        if !(low.is_finite() && high.is_finite() && (high - low).max_element() > MIN_SIZE) {
            return Err(AssetError::broken("its triangles have no size"));
        }
        let (has_morphs, has_lines) = (self.has_morphs, self.has_lines);
        Ok(Geometry { meshes, bounds: [low, high], has_morphs, has_lines })
    }
}

fn too_large() -> AssetError {
    AssetError::new(
        format!("the model has more than {MAX_TRIANGLES} triangles or {MAX_VERTICES} corners"),
        "Export a simpler version; most game models have fewer than 100000 triangles.",
    )
}

fn read_primitive(
    source: &Source,
    primitive: &Primitive<'_>,
    place: Mat4,
) -> Result<(Vec<Vertex>, Vec<u32>), AssetError> {
    let mut vertices = read_vertices(source, primitive, place)?;
    let mut indices: Vec<u32> = match primitive.indices() {
        Some(accessor) => read_indices(source, &accessor)?,
        None => (0..).zip(&vertices).map(|(index, _)| index).collect(),
    };
    if !indices.len().is_multiple_of(3) {
        return Err(AssetError::broken("a triangle is not whole"));
    }
    if indices.iter().any(|index| *index as usize >= vertices.len()) {
        return Err(AssetError::broken("a triangle uses a corner that does not exist"));
    }
    if place.determinant() < 0.0 {
        // A mirrored part shows its triangles from behind.
        for triangle in indices.as_chunks_mut::<3>().0 {
            triangle.swap(1, 2);
        }
    }
    if primitive.get(&Semantic::Normals).is_none() {
        vertices = flatten(&vertices, &indices);
        indices = (0..).zip(&vertices).map(|(index, _)| index).collect();
        return Ok((vertices, indices));
    }
    Ok(keep_used(&vertices, &indices))
}

/// Leaves out the corners that no triangle uses.
fn keep_used(vertices: &[Vertex], indices: &[u32]) -> (Vec<Vertex>, Vec<u32>) {
    let mut places = vec![None; vertices.len()];
    let mut kept = Vec::new();
    let mut keep = |index: &u32| {
        let at = *index as usize;
        let (place, vertex) = (places.get_mut(at)?, vertices.get(at)?);
        if place.is_none() {
            *place = Some(u32::try_from(kept.len()).ok()?);
            kept.push(*vertex);
        }
        *place
    };
    let indices = indices.iter().filter_map(&mut keep).collect();
    (kept, indices)
}

fn read_vertices(
    source: &Source,
    primitive: &Primitive<'_>,
    place: Mat4,
) -> Result<Vec<Vertex>, AssetError> {
    let read = |semantic| primitive.get(&semantic);
    let count = read(Semantic::Positions).map_or(0, |it| it.count());
    let positions = read(Semantic::Positions).map(|it| read_floats::<3>(source, &it, count));
    let normals = read(Semantic::Normals).map(|it| read_floats::<3>(source, &it, count));
    let uvs = read(Semantic::TexCoords(0)).map(|it| read_floats::<2>(source, &it, count));
    let colors = read(Semantic::Colors(0)).map(|it| read_colors(source, &it, count));
    let positions = positions.transpose()?.unwrap_or_default();
    let (normals, uvs, colors) = (normals.transpose()?, uvs.transpose()?, colors.transpose()?);
    // Normals turn with the surface, not with its points, when the scale is uneven.
    let turn = Mat3::from_mat4(place);
    let turn = Mat3::from_cols(
        turn.y_axis.cross(turn.z_axis),
        turn.z_axis.cross(turn.x_axis),
        turn.x_axis.cross(turn.y_axis),
    )
    .mul_scalar(turn.determinant().signum());
    let vertex = |(index, position): (usize, &[f32; 3])| {
        let position = place.transform_point3((*position).into());
        if position.abs().max_element() > MAX_COORDINATE || position.is_nan() {
            return Err(AssetError::broken("a corner is too far away"));
        }
        let normal = normals.as_ref().and_then(|it| it.get(index)).copied().unwrap_or_default();
        let uv = uvs.as_ref().and_then(|it| it.get(index)).copied().unwrap_or_default();
        let color = colors.as_ref().and_then(|it| it.get(index)).copied().unwrap_or([1.0; 4]);
        Ok(Vertex {
            position,
            normal: turn.mul_vec3(normal.into()).try_normalize().unwrap_or(Vec3::Y),
            uv,
            color: color.map(|it| (it.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16),
        })
    };
    positions.iter().enumerate().map(vertex).collect()
}

/// Reads colours with or without opacity.
fn read_colors(
    source: &Source,
    accessor: &Accessor<'_>,
    count: usize,
) -> Result<Vec<[f32; 4]>, AssetError> {
    if accessor.dimensions() == Dimensions::Vec4 {
        return read_floats::<4>(source, accessor, count);
    }
    let colors = read_floats::<3>(source, accessor, count)?;
    Ok(colors.into_iter().map(|[r, g, b]| [r, g, b, 1.0]).collect())
}

/// Gives each triangle its own corners, pointing straight away from it.
fn flatten(vertices: &[Vertex], indices: &[u32]) -> Vec<Vertex> {
    let mut flat = Vec::with_capacity(indices.len());
    for triangle in indices.as_chunks::<3>().0 {
        let corners = triangle.iter().filter_map(|index| vertices.get(*index as usize)).copied();
        let mut corners: Vec<Vertex> = corners.collect();
        if let [a, b, c] = corners[..] {
            let across = (b.position - a.position).cross(c.position - a.position);
            let normal = across.try_normalize().unwrap_or(Vec3::Y);
            corners.iter_mut().for_each(|corner| corner.normal = normal);
        }
        flat.append(&mut corners);
    }
    flat
}
