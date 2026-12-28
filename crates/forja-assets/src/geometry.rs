use std::collections::BTreeMap;

use glam::{Mat3, Mat4, Vec3};
use gltf::accessor::Dimensions;
use gltf::mesh::Mode;
use gltf::{Accessor, Primitive, Semantic};

use crate::accessor::{read_bones, read_floats, read_indices};
use crate::material;
use crate::rig::place_corner;
use crate::shapes::{MAX_SHIFTS, Origin, facing, read_targets, shifts, too_many_shapes};
use crate::source::Source;
use crate::tree::{RigBuilder, Tree};
use crate::{AssetError, MAX_TRIANGLES, MAX_VERTICES, Mesh, Rig, Shift, Vertex};

/// Largest coordinate of a model, before it is scaled to its entity.
pub(crate) const MAX_COORDINATE: f32 = 1e9;

/// Most corners read from the file. Several parts may share a list and use a little of it each.
const MAX_READ_VERTICES: usize = 20_000_000;
/// Smallest longest side of a model, before it is scaled to its entity.
const MIN_SIZE: f32 = 1e-6;
/// Most materials of one model. Each one is drawn apart.
const MAX_MATERIALS: usize = 256;

/// Every triangle of the file, in its place and by material.
pub(crate) struct Geometry {
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) rig: Option<Rig>,
    pub(crate) bounds: [Vec3; 2],
    pub(crate) has_lines: bool,
    /// Whether a corner follows more than four bones.
    pub(crate) has_more_bones: bool,
}

/// How the corners of a part get to their place.
struct Hold {
    /// Where they go before any bone moves them.
    place: Mat4,
    is_mirrored: bool,
    /// The bones the file names by number, or the only one that moves the whole part.
    bones: Vec<u16>,
    has_skin: bool,
    /// The number of its first shape.
    first_shape: usize,
}

/// Collects the triangles of each material while the parts of the file are visited.
struct Builder<'a> {
    source: &'a Source,
    meshes: BTreeMap<Option<usize>, Mesh>,
    /// Corners read, also those that no triangle uses.
    read: usize,
    vertices: usize,
    triangles: usize,
    shifts: usize,
    has_lines: bool,
    has_more_bones: bool,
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
            shifts: 0,
            has_lines: false,
            has_more_bones: false,
        };
        let tree = Tree::read(document)?;
        let mut rig = RigBuilder::new(source, &tree);
        for (index, part) in tree.parts.iter().enumerate() {
            let Some(mesh) = part.node.mesh() else { continue };
            // The bones place a mesh that has them, not the part it is in.
            let first_shape = rig.add_shapes(index)?;
            let hold = if let Some(skin) = part.node.skin() {
                let bones = rig.bones_of_skin(&skin)?;
                let is_mirrored = bones.first().is_some_and(|bone| rig.is_mirrored(*bone));
                Hold { place: Mat4::IDENTITY, is_mirrored, bones, has_skin: true, first_shape }
            } else {
                let is_mirrored = part.place.determinant() < 0.0;
                let (place, bone) = if part.moves {
                    (Mat4::IDENTITY, rig.bone_of_part(index)?)
                } else {
                    (part.place, 0)
                };
                Hold { place, is_mirrored, bones: vec![bone], has_skin: false, first_shape }
            };
            for primitive in mesh.primitives() {
                builder.add(&primitive, &hold)?;
            }
        }
        builder.finish(rig.finish()?)
    }
}

impl Builder<'_> {
    fn add(&mut self, primitive: &Primitive<'_>, hold: &Hold) -> Result<(), AssetError> {
        self.has_more_bones |= hold.has_skin && primitive.get(&Semantic::Joints(1)).is_some();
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
        // Each shape has its own positions and normals, and without normals they come from each
        // triangle.
        let is_flat = primitive.get(&Semantic::Normals).is_none();
        let of_shapes = if is_flat { corners.max(positions.count()) } else { positions.count() };
        let lists = primitive.morph_targets().len().saturating_mul(2);
        self.read = self.read.saturating_add(of_shapes.saturating_mul(lists));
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
        let Mesh { vertices, indices, shifts, .. } = read_primitive(self.source, primitive, hold)?;
        self.shifts = self.shifts.saturating_add(shifts.len());
        if self.shifts > MAX_SHIFTS {
            return Err(too_many_shapes());
        }
        let start = u32::try_from(mesh.vertices.len()).unwrap_or(u32::MAX);
        let added = vertices.len();
        mesh.vertices.extend(vertices);
        mesh.shifts.extend(
            shifts.into_iter().map(|it| Shift { corner: it.corner.saturating_add(start), ..it }),
        );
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

    fn finish(self, rig: Option<Rig>) -> Result<Geometry, AssetError> {
        let meshes = self.meshes.into_values();
        let meshes: Vec<Mesh> = meshes.filter(|mesh| !mesh.indices.is_empty()).collect();
        let bones = rig.as_ref().map(|rig| rig.pose(&[]));
        let weights = rig.as_ref().map(|rig| rig.weights(&[], &BTreeMap::new()));
        let weights = weights.unwrap_or_default();
        let place = |vertex: &Vertex| match &bones {
            Some(bones) => place_corner(vertex, bones),
            None => vertex.position,
        };
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for mesh in &meshes {
            for position in mesh.shaped(&weights).iter().map(place) {
                check_place(position)?;
                (low, high) = (low.min(position), high.max(position));
            }
        }
        if meshes.is_empty() {
            return Err(AssetError::new(
                "the model has no triangles",
                "Export the meshes, with their modifiers applied.",
            ));
        }
        if !(low.is_finite() && high.is_finite() && (high - low).max_element() > MIN_SIZE) {
            return Err(AssetError::broken("its triangles have no size"));
        }
        Ok(Geometry {
            meshes,
            rig,
            bounds: [low, high],
            has_lines: self.has_lines,
            has_more_bones: self.has_more_bones,
        })
    }
}

fn too_large() -> AssetError {
    AssetError::new(
        format!("the model has more than {MAX_TRIANGLES} triangles or {MAX_VERTICES} corners"),
        "Export a simpler version; most game models have fewer than 100000 triangles.",
    )
}

fn check_place(position: Vec3) -> Result<(), AssetError> {
    if position.abs().max_element() > MAX_COORDINATE || position.is_nan() {
        return Err(AssetError::broken("a corner is too far away"));
    }
    Ok(())
}

/// The triangles of `primitive`, still without their material.
fn read_primitive(
    source: &Source,
    primitive: &Primitive<'_>,
    hold: &Hold,
) -> Result<Mesh, AssetError> {
    let vertices = read_vertices(source, primitive, hold)?;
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
    if hold.is_mirrored {
        // A mirrored part shows its triangles from behind.
        for triangle in indices.as_chunks_mut::<3>().0 {
            triangle.swap(1, 2);
        }
    }
    let targets = read_targets(source, primitive, hold.first_shape, vertices.len())?;
    let is_flat = primitive.get(&Semantic::Normals).is_none();
    let (kept, vertices, indices) = if is_flat {
        let flat = flatten(&vertices, &indices);
        let each = (0..).zip(&flat).map(|(index, _)| index).collect();
        (indices, flat, each)
    } else {
        keep_used(&vertices, &indices)
    };
    let turn = (!is_flat).then(|| turn_of(hold.place));
    let origin = Origin { corners: &kept, place: hold.place, turn };
    let shifts = shifts(&targets, &origin, &vertices);
    for shift in &shifts {
        check_place(shift.position)?;
    }
    Ok(Mesh { vertices, indices, shifts, ..Mesh::default() })
}

/// Leaves out the corners that no triangle uses. The first list says which ones it keeps.
fn keep_used(vertices: &[Vertex], indices: &[u32]) -> (Vec<u32>, Vec<Vertex>, Vec<u32>) {
    let mut places = vec![None; vertices.len()];
    let (mut from, mut kept) = (Vec::new(), Vec::new());
    let mut keep = |index: &u32| {
        let at = *index as usize;
        let (place, vertex) = (places.get_mut(at)?, vertices.get(at)?);
        if place.is_none() {
            *place = Some(u32::try_from(kept.len()).ok()?);
            kept.push(*vertex);
            from.push(*index);
        }
        *place
    };
    let indices = indices.iter().filter_map(&mut keep).collect();
    (from, kept, indices)
}

fn read_vertices(
    source: &Source,
    primitive: &Primitive<'_>,
    hold: &Hold,
) -> Result<Vec<Vertex>, AssetError> {
    let read = |semantic| primitive.get(&semantic);
    let count = read(Semantic::Positions).map_or(0, |it| it.count());
    let positions = read(Semantic::Positions).map(|it| read_floats::<3>(source, &it, count));
    let normals = read(Semantic::Normals).map(|it| read_floats::<3>(source, &it, count));
    let uvs = read(Semantic::TexCoords(0)).map(|it| read_floats::<2>(source, &it, count));
    let colors = read(Semantic::Colors(0)).map(|it| read_colors(source, &it, count));
    let positions = positions.transpose()?.unwrap_or_default();
    let (normals, uvs, colors) = (normals.transpose()?, uvs.transpose()?, colors.transpose()?);
    let influences = read_influences(source, primitive, hold, count)?;
    let only = hold.bones.first().copied().unwrap_or_default();
    let place = hold.place;
    let turn = turn_of(place);
    let vertex = |(index, position): (usize, &[f32; 3])| {
        let position = place.transform_point3((*position).into());
        check_place(position)?;
        let (bones, weights) = influences.get(index).copied().unwrap_or_else(|| follow(only));
        let normal = normals.as_ref().and_then(|it| it.get(index)).copied().unwrap_or_default();
        let uv = uvs.as_ref().and_then(|it| it.get(index)).copied().unwrap_or_default();
        let color = colors.as_ref().and_then(|it| it.get(index)).copied().unwrap_or([1.0; 4]);
        Ok(Vertex {
            position,
            normal: turn.mul_vec3(normal.into()).try_normalize().unwrap_or(Vec3::Y),
            uv,
            color: color.map(|it| (it.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16),
            bones,
            weights,
        })
    };
    positions.iter().enumerate().map(vertex).collect()
}

/// What turns the normals of what `place` moves. They turn with the surface, not with its points,
/// when the scale is uneven.
fn turn_of(place: Mat4) -> Mat3 {
    let turn = Mat3::from_mat4(place);
    let across = Mat3::from_cols(
        turn.y_axis.cross(turn.z_axis),
        turn.z_axis.cross(turn.x_axis),
        turn.x_axis.cross(turn.y_axis),
    );
    across.mul_scalar(turn.determinant().signum())
}

/// The four bones that move each corner and how much; nothing when one moves the whole part.
fn read_influences(
    source: &Source,
    primitive: &Primitive<'_>,
    hold: &Hold,
    count: usize,
) -> Result<Vec<Influences>, AssetError> {
    if !hold.has_skin {
        return Ok(Vec::new());
    }
    let read = |semantic| primitive.get(&semantic);
    let Some((bones, weights)) = read(Semantic::Joints(0)).zip(read(Semantic::Weights(0))) else {
        return Err(AssetError::broken("a mesh with bones does not say which ones move it"));
    };
    let bones = read_bones(source, &bones, count)?;
    let weights = read_floats::<4>(source, &weights, count)?;
    let influences = bones.into_iter().zip(weights).map(|(bones, weights)| {
        let weights = share_out(weights);
        let mut found = [0; 4];
        for ((found, bone), weight) in found.iter_mut().zip(bones).zip(weights) {
            if weight > 0 {
                let bone = hold.bones.get(usize::from(bone)).copied();
                *found = bone.ok_or_else(|| AssetError::broken("a corner follows no real bone"))?;
            }
        }
        // Without any weight the first one is as good as another.
        let only = hold.bones.first().copied().unwrap_or_default();
        Ok(if weights == [0; 4] { follow(only) } else { (found, weights) })
    });
    influences.collect()
}

/// Bones and how much each counts, as [`Vertex`] has them.
type Influences = ([u16; 4], [u16; 4]);

fn follow(bone: u16) -> Influences {
    ([bone, 0, 0, 0], [u16::MAX, 0, 0, 0])
}

/// Makes the weights add up to exactly 65535; all 0 when there is nothing to share.
fn share_out(weights: [f32; 4]) -> [u16; 4] {
    let weights = weights.map(|it| it.clamp(0.0, MAX_COORDINATE));
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return [0; 4];
    }
    let mut shares = weights.map(|it| (it / total * f32::from(u16::MAX)) as u16);
    let given = shares.iter().fold(0, |sum: u16, share| sum.saturating_add(*share));
    if let Some(largest) = shares.iter_mut().max() {
        *largest = largest.saturating_add(u16::MAX.saturating_sub(given));
    }
    shares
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
            let normal = facing(&[a, b, c].map(|it| it.position)).unwrap_or(Vec3::Y);
            corners.iter_mut().for_each(|corner| corner.normal = normal);
        }
        flat.append(&mut corners);
    }
    flat
}
