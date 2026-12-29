use std::collections::BTreeMap;
use std::f32::consts::PI;

use forja_assets::{Layer, Material, Model, Rig};
use forja_render::{Frame, Item, PlacedModel};
use forja_schema::Shape;
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

use crate::tree::{Tree, Triangle};

/// The slices and bands of a ball, as `item.wgsl` draws it.
const SLICES: u32 = 24;
const BANDS: u32 = 13;

/// Every triangle of a frame, in its place.
pub(crate) struct Geometry {
    pub(crate) tree: Tree,
    pub(crate) corners: Vec<[Corner; 3]>,
    /// Which of `things` each triangle is a part of.
    pub(crate) owners: Vec<u32>,
    pub(crate) things: Vec<Thing>,
}

#[derive(Clone, Copy)]
pub(crate) struct Corner {
    pub(crate) place: Vec3,
    pub(crate) normal: Vec3,
    pub(crate) uv: Vec2,
    /// It multiplies the colour of the material.
    pub(crate) color: Vec4,
}

pub(crate) struct Thing {
    /// The one of its item.
    pub(crate) id: u64,
    /// The name of its model and which of its meshes, or nothing for a shape.
    pub(crate) mesh: Option<(String, usize)>,
    pub(crate) tint: Vec3,
}

impl Geometry {
    pub(crate) fn new(frame: &Frame, models: &BTreeMap<String, Model>) -> Self {
        let mut corners = Vec::new();
        let mut owners = Vec::new();
        let mut things = Vec::new();
        let mut add = |thing: Thing, triangles: Vec<[Corner; 3]>| {
            owners.resize(owners.len() + triangles.len(), things.len() as u32);
            corners.extend(triangles);
            things.push(thing);
        };
        // What was not loaded is drawn as a shape.
        let is_there = |it: &&PlacedModel| models.contains_key(&it.model);
        let missing = frame.models.iter().filter(|it| !is_there(it)).map(|it| &it.item);
        for item in frame.items.iter().chain(missing) {
            let thing = Thing { id: item.id, mesh: None, tint: Vec3::ONE };
            add(thing, triangles_of_shape(item));
        }
        for placed in frame.models.iter().filter(is_there) {
            let model = &models[&placed.model];
            let tint = Vec3::from(placed.item.color);
            for (index, triangles) in
                triangles_of_model(model, placed, frame).into_iter().enumerate()
            {
                let mesh = Some((placed.model.clone(), index));
                add(Thing { id: placed.item.id, mesh, tint }, triangles);
            }
        }
        let flat = |[a, b, c]: &[Corner; 3]| Triangle {
            corner: a.place,
            sides: [b.place - a.place, c.place - a.place],
        };
        let tree = Tree::new(&corners.iter().map(flat).collect::<Vec<_>>());
        Self { tree, corners, owners, things }
    }

    /// The material of a triangle, if it is of a model.
    pub(crate) fn material<'a>(
        &self,
        triangle: u32,
        models: &'a BTreeMap<String, Model>,
    ) -> Option<(&'a Model, &'a Material)> {
        let thing = &self.things[self.owners[triangle as usize] as usize];
        let (name, mesh) = thing.mesh.as_ref()?;
        let model = models.get(name)?;
        Some((model, &model.meshes[*mesh].material))
    }
}

fn triangles_of_shape(item: &Item) -> Vec<[Corner; 3]> {
    let turn = Quat::from_array(item.rotation);
    let middle = Vec3::from(item.position);
    let color = Vec3::from(item.color).extend(1.0);
    let corner = |(place, normal): (Vec3, Vec3)| Corner {
        place: middle + turn * place,
        normal: turn * normal,
        uv: Vec2::ZERO,
        color,
    };
    let quad = |[a, b, c, d]: [(Vec3, Vec3); 4]| {
        let [a, b, c, d] = [a, b, c, d].map(corner);
        [[a, b, c], [a, c, d]]
    };
    let size = Vec3::from(item.size);
    if item.shape == Shape::Box {
        let faces = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().flat_map(|it| [it, -it]);
        let face = |normal: Vec3| {
            let up = if normal.y == 0.0 { Vec3::Y } else { Vec3::Z };
            let across = up.cross(normal);
            let ends = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            quad(ends.map(|(x, y)| ((normal + across * x + up * y) * size / 2.0, normal)))
        };
        return faces.flat_map(face).collect();
    }
    let half_side = if item.shape == Shape::Ball { 0.0 } else { (size.y - size.x).max(0.0) / 2.0 };
    let radii = Vec3::new(size.x, size.y - 2.0 * half_side, size.z) / 2.0;
    let at = |row: u32, slice: u32| {
        // The equator is there twice, once for each half.
        let is_top = row > BANDS / 2;
        let step = (if is_top { row - 1 } else { row }) as f32;
        let latitude = PI * (step / (BANDS - 1) as f32 - 0.5);
        let longitude = 2.0 * PI * (slice % SLICES) as f32 / SLICES as f32;
        let flat = latitude.cos();
        let way = Vec3::new(flat * longitude.sin(), latitude.sin(), flat * longitude.cos());
        let middle = Vec3::Y * if is_top { half_side } else { -half_side };
        (middle + way * radii, (way / radii).normalize())
    };
    let patches = (0..BANDS).flat_map(|row| (0..SLICES).map(move |slice| (row, slice)));
    let patches = patches.flat_map(|(row, slice)| {
        quad([at(row, slice), at(row, slice + 1), at(row + 1, slice + 1), at(row + 1, slice)])
    });
    patches.filter(has_area).collect()
}

fn has_area([a, b, c]: &[Corner; 3]) -> bool {
    (b.place - a.place).cross(c.place - a.place).length_squared() > 0.0
}

/// The triangles of each mesh.
fn triangles_of_model(model: &Model, placed: &PlacedModel, frame: &Frame) -> Vec<Vec<[Corner; 3]>> {
    let whole = place_of(model, placed);
    let moments = placed.animation.as_ref().map(|it| it.moments(frame.tick)).unwrap_or_default();
    let layers: Vec<_> = moments
        .iter()
        .map(|moment| Layer {
            animation: moment.name,
            seconds: moment.ticks * f64::from(frame.tick_seconds),
            repeats: !moment.once,
            weight: moment.weight,
        })
        .collect();
    let pose = model.rig.as_ref().map(|rig| rig.pose(&layers));
    let weights = model.rig.as_ref().map(|rig| rig.weights(&layers, &placed.expression));
    let tint = Vec3::from(placed.item.color).extend(1.0);
    let of_mesh = |mesh: &forja_assets::Mesh| {
        let vertices = mesh.shaped(weights.as_deref().unwrap_or_default());
        let corners: Vec<Corner> = vertices
            .iter()
            .map(|vertex| {
                let held = pose.as_ref().map(|pose| {
                    let bones = vertex.bones.into_iter().zip(vertex.weights);
                    bones.fold(Mat4::ZERO, |sum, (bone, weight)| {
                        sum + pose[usize::from(bone)] * (f32::from(weight) / 65535.0)
                    })
                });
                let (mut place, mut normal) = (vertex.position, vertex.normal);
                if let Some(held) = held {
                    place = held.transform_point3(place);
                    let turn = Mat3::from_mat4(held);
                    let side = if turn.determinant() >= 0.0 { 1.0 } else { -1.0 };
                    let across = [
                        turn.y_axis.cross(turn.z_axis),
                        turn.z_axis.cross(turn.x_axis),
                        turn.x_axis.cross(turn.y_axis),
                    ];
                    normal = Mat3::from_cols(across[0], across[1], across[2]) * normal * side;
                }
                Corner {
                    place: whole.transform_point3(place),
                    normal: whole.transform_vector3(normal).normalize_or_zero(),
                    uv: vertex.uv.into(),
                    color: Vec4::from_array(vertex.color.map(|it| f32::from(it) / 65535.0)) * tint,
                }
            })
            .collect();
        let triangles = mesh.indices.as_chunks::<3>().0.iter();
        triangles.map(|it| it.map(|index| corners[index as usize])).filter(has_area).collect()
    };
    model.meshes.iter().map(of_mesh).collect()
}

/// Moves a point of the model to its place: as large as fits in the size of the item, or as high if it
/// has bones.
fn place_of(model: &Model, placed: &PlacedModel) -> Mat4 {
    let [low, high] = model.bounds;
    let (room, extent) = (Vec3::from(placed.item.size), high - low);
    let scale = if model.rig.as_ref().is_some_and(Rig::has_bones) && extent.y > 0.0 {
        room.y / extent.y
    } else {
        let sides = [0, 1, 2].into_iter().filter(|axis| extent[*axis] > 0.0);
        sides.map(|axis| room[axis] / extent[axis]).fold(f32::INFINITY, f32::min)
    };
    let turn = Quat::from_array(placed.item.rotation);
    Mat4::from_scale_rotation_translation(Vec3::splat(scale), turn, placed.item.position.into())
        * Mat4::from_translation(-low.midpoint(high))
}
