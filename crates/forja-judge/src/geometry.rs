use std::collections::BTreeMap;
use std::f32::consts::PI;

use forja_assets::{Layer, Material, Model, Rig};
use forja_render::{
    ClothCorner, Frame, Item, OnBone, PlacedModel, triangles_of_cloth, triangles_of_piece,
};
use forja_schema::Shape;
use glam::{BVec3, Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

use crate::bent::Bent;
use crate::land::Land;
use crate::paths::Lands;
use crate::skins::{Skins, Stand, Worn};
use crate::tree::{Bounds, Boxes, Touch, Tree, Triangle};

/// The slices and bands of a ball, as `item.wgsl` draws it.
const SLICES: u32 = 24;
const BANDS: u32 = 13;

/// Every triangle of a frame, in its place.
pub(crate) struct Geometry {
    /// What is in one place. The first part.
    single: Mesh,
    /// The models that are in many places, each one once.
    copied: Vec<Mesh>,
    /// A part for each of those places.
    copies: Vec<Copied>,
    around_copies: Boxes,
    /// The last parts.
    lands: Vec<Land>,
    things: Vec<Thing>,
}

/// Triangles that go together.
struct Mesh {
    tree: Tree,
    corners: Vec<[Corner; 3]>,
    /// Which of `things` each triangle is a part of.
    owners: Vec<u32>,
}

/// One of the places of a model.
struct Copied {
    mesh: usize,
    place: Mat4,
    back: Mat4,
    stand: Stand,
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
    pub(crate) kind: Kind,
    pub(crate) tint: Vec3,
    /// The material of the game that it has, if it can be followed.
    pub(crate) worn: Option<Worn>,
    stand: Stand,
}

/// What says how a thing looks before a material of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Shape,
    /// The name of a model, and which of its meshes.
    Model(String, usize),
    /// Both its sides are seen.
    Cloth,
    /// A part of something that broke.
    Piece,
}

impl Mesh {
    fn new(corners: Vec<[Corner; 3]>, owners: Vec<u32>) -> Self {
        let flat = |[a, b, c]: &[Corner; 3]| Triangle {
            corner: a.place,
            sides: [b.place - a.place, c.place - a.place],
        };
        let tree = Tree::new(&corners.iter().map(flat).collect::<Vec<_>>());
        Self { tree, corners, owners }
    }
}

impl Geometry {
    pub(crate) fn new(
        frame: &Frame,
        models: &BTreeMap<String, Model>,
        lands: &Lands,
        skins: &Skins<'_>,
    ) -> Self {
        let (mut corners, mut owners, mut things) = (Vec::new(), Vec::new(), Vec::new());
        // What was not loaded is drawn as a shape.
        let is_there = |it: &&PlacedModel| models.contains_key(&it.model);
        let missing = frame.models.iter().filter(|it| !is_there(it)).map(|it| &it.item);
        let items = frame.items.iter().chain(missing).map(|it| (it, None));
        let coated = frame.coats.iter().map(|it| (&it.item, skins.worn(&it.coat)));
        for (item, worn) in items.chain(coated) {
            let bent = Bent::new((item, worn.as_ref()), frame, skins);
            let triangles = bent.map_or_else(|| triangles_of_shape(item), |it| it.shape());
            owners.resize(owners.len() + triangles.len(), things.len() as u32);
            corners.extend(triangles);
            things.push(Thing {
                id: item.id,
                kind: Kind::Shape,
                tint: Vec3::ONE,
                worn,
                stand: Stand::of(item),
            });
        }
        for cloth in &frame.cloths {
            let carry = carried(frame, models, cloth.on.as_ref());
            // What the sheet measures, with its folds.
            let [width, height, depth] = cloth.item.size;
            let item = Item { size: [width * cloth.cloth.fullness, height, depth], ..cloth.item };
            let whole = Vec2::new(item.size[0], item.size[1]).max(Vec2::splat(0.001));
            let color = Vec3::from(item.color).extend(1.0);
            let corner = |it: ClothCorner| {
                let uv = Vec2::from(it.along) / whole;
                Corner { place: it.place, normal: it.normal, uv, color }
            };
            let triangles = triangles_of_cloth(cloth, &carry).into_iter();
            corners.extend(triangles.map(|it| it.map(corner)).filter(has_area));
            owners.resize(corners.len(), things.len() as u32);
            let worn = cloth.coat.as_ref().and_then(|it| skins.worn(it));
            things.push(Thing {
                id: item.id,
                kind: Kind::Cloth,
                tint: Vec3::ONE,
                worn,
                stand: Stand::of(&item),
            });
        }
        for piece in &frame.pieces {
            let color = Vec3::from(piece.item.color).extend(1.0);
            let corner = |(place, normal)| Corner { place, normal, uv: Vec2::ZERO, color };
            let triangles = triangles_of_piece(piece).into_iter();
            corners.extend(triangles.map(|it| it.map(corner)).filter(has_area));
            owners.resize(corners.len(), things.len() as u32);
            things.push(Thing {
                id: piece.item.id,
                kind: Kind::Piece,
                tint: Vec3::ONE,
                worn: None,
                stand: Stand::of(&piece.item),
            });
        }
        let mut found = Vec::new();
        for placed in frame.models.iter().filter(is_there) {
            let model = &models[&placed.model];
            if let Some(heights) = lands.get(&placed.model) {
                let place = place_of(model, placed);
                found.push(Land::new(heights, (model, placed.item.color), place, things.len()));
            }
            let worn = placed.coat.as_ref().and_then(|it| skins.worn(it));
            let bent = Bent::new((&placed.item, worn.as_ref()), frame, skins);
            let whole = place_of(model, placed);
            let of_model = triangles_of_model((model, placed), frame, (whole, bent.as_ref()));
            add_model((placed, skins), of_model, (&mut corners, &mut owners, &mut things));
        }
        let (mut copied, mut copies) = (Vec::new(), Vec::new());
        for group in &frame.groups {
            let Some(model) = models.get(&group.model.model) else { continue };
            let worn = group.model.coat.as_ref().and_then(|it| skins.worn(it));
            if worn.as_ref().is_some_and(|it| skins.bend(it).is_some()) {
                // Each one moves in its own way.
                for copy in group.copies.iter() {
                    let copy = place_of_copy(&group.model, copy);
                    let bent = Bent::new((&copy.item, worn.as_ref()), frame, skins);
                    let whole = (place_of(model, &copy), bent.as_ref());
                    let of_model = triangles_of_model((model, &copy), frame, whole);
                    add_model((&copy, skins), of_model, (&mut corners, &mut owners, &mut things));
                }
                continue;
            }
            let (mut corners, mut owners) = (Vec::new(), Vec::new());
            let of_model = triangles_of_model((model, &group.model), frame, (Mat4::IDENTITY, None));
            add_model((&group.model, skins), of_model, (&mut corners, &mut owners, &mut things));
            copies.extend(group.copies.iter().map(|copy| {
                let copy = place_of_copy(&group.model, copy);
                let place = place_of(model, &copy);
                let stand = Stand::of(&copy.item);
                Copied { mesh: copied.len(), place, back: place.inverse(), stand }
            }));
            copied.push(Mesh::new(corners, owners));
        }
        let single = Mesh::new(corners, owners);
        let bounds = |copy: &Copied| {
            let Bounds(low, high) = copied[copy.mesh].tree.bounds();
            let corners = (0..8).map(|it| {
                let corner =
                    Vec3::select(BVec3::new(it & 1 > 0, it & 2 > 0, it & 4 > 0), high, low);
                let corner = copy.place.transform_point3(corner);
                Bounds(corner, corner)
            });
            corners.fold(Bounds::NONE, Bounds::with)
        };
        copies.retain(|it: &Copied| !copied[it.mesh].corners.is_empty());
        let around_copies = Boxes::new(&copies.iter().map(bounds).collect::<Vec<_>>());
        Self { single, copied, copies, around_copies, lands: found, things }
    }

    /// The nearest triangle that a ray touches before `far` and that `accepts` takes, or with `ANY` the
    /// first one that is found.
    pub(crate) fn touch<const ANY: bool>(
        &self,
        start: Vec3,
        toward: Vec3,
        far: f32,
        mut accepts: impl FnMut(&Touch) -> bool,
    ) -> Option<Touch> {
        let mut found = self.single.tree.touch::<ANY>(start, toward, far, &mut accepts);
        let distance = |it: &Option<Touch>| match it {
            Some(_) if ANY => f32::NEG_INFINITY,
            Some(touch) => touch.distance,
            None => far,
        };
        self.around_copies.visit(start, toward, distance(&found), |_, index, far| {
            let copy = &self.copies[index as usize];
            // It is as many times its length, so that the distance is the same.
            let (start, toward) =
                (copy.back.transform_point3(start), copy.back.transform_vector3(toward));
            let mine = |touch: &Touch| Touch { part: index + 1, ..*touch };
            let accepts = |touch: &Touch| accepts(&mine(touch));
            let touch = self.copied[copy.mesh].tree.touch::<ANY>(start, toward, far, accepts)?;
            found = Some(mine(&touch));
            Some(distance(&found))
        });
        for (part, land) in (self.copies.len() as u32 + 1..).zip(&self.lands) {
            let mine = |touch: &Touch| Touch { part, ..*touch };
            let far = distance(&found);
            let accepts = |touch: &Touch| accepts(&mine(touch));
            found = land.touch::<ANY>(start, toward, far, accepts).map(|it| mine(&it)).or(found);
        }
        found
    }

    fn land(&self, touch: &Touch) -> Option<&Land> {
        self.lands.get((touch.part as usize).checked_sub(self.copies.len() + 1)?)
    }

    /// The copy that a ray touched and its triangles, or those of what is in one place.
    fn mesh(&self, touch: &Touch) -> (Option<&Copied>, &Mesh) {
        let copy = (touch.part as usize).checked_sub(1).and_then(|it| self.copies.get(it));
        (copy, copy.map_or(&self.single, |it| &self.copied[it.mesh]))
    }

    /// The corners of the triangle that a ray touched.
    pub(crate) fn corners(&self, touch: &Touch) -> [Corner; 3] {
        if let Some(land) = self.land(touch) {
            return land.corners(touch.triangle);
        }
        let (copy, mesh) = self.mesh(touch);
        let corners = mesh.corners[touch.triangle as usize];
        let Some(copy) = copy else { return corners };
        corners.map(|it| Corner {
            place: copy.place.transform_point3(it.place),
            normal: copy.place.transform_vector3(it.normal).normalize_or_zero(),
            ..it
        })
    }

    pub(crate) fn thing(&self, touch: &Touch) -> &Thing {
        let owner = self.land(touch).map_or_else(
            || self.mesh(touch).1.owners[touch.triangle as usize] as usize,
            |land| land.owner,
        );
        &self.things[owner]
    }

    /// Where the thing of a triangle is.
    pub(crate) fn stand(&self, touch: &Touch) -> Stand {
        let copy = (touch.part as usize).checked_sub(1).and_then(|it| self.copies.get(it));
        copy.map_or(self.thing(touch).stand, |it| it.stand)
    }

    /// The material of a triangle, if it is of a model.
    pub(crate) fn material<'a>(
        &self,
        touch: &Touch,
        models: &'a BTreeMap<String, Model>,
    ) -> Option<(&'a Model, &'a Material)> {
        let Kind::Model(name, mesh) = &self.thing(touch).kind else { return None };
        let model = models.get(name)?;
        Some((model, &model.meshes[*mesh].material))
    }

    /// How many triangles there are.
    pub(crate) fn count(&self) -> usize {
        let of_copies = self.copies.iter().map(|it| self.copied[it.mesh].corners.len());
        let of_lands = self.lands.iter().map(Land::count);
        self.single.corners.len() + of_copies.sum::<usize>() + of_lands.sum::<usize>()
    }
}

/// Adds the triangles of each mesh of a model.
fn add_model(
    (placed, skins): (&PlacedModel, &Skins<'_>),
    meshes: Vec<Vec<[Corner; 3]>>,
    (corners, owners, things): (&mut Vec<[Corner; 3]>, &mut Vec<u32>, &mut Vec<Thing>),
) {
    for (index, triangles) in meshes.into_iter().enumerate() {
        owners.resize(owners.len() + triangles.len(), things.len() as u32);
        corners.extend(triangles);
        things.push(Thing {
            id: placed.item.id,
            kind: Kind::Model(placed.model.clone(), index),
            tint: placed.item.color.into(),
            worn: placed.coat.as_ref().and_then(|it| skins.worn(it)),
            stand: Stand::of(&placed.item),
        });
    }
}

/// One of the copies of a model, from the middle of its bottom, how much it is turned around y in degrees
/// and its size.
fn place_of_copy(model: &PlacedModel, [x, y, z, turn, scale]: &[f32; 5]) -> PlacedModel {
    let whole = Quat::from_array(model.item.rotation);
    let size = Vec3::from(model.item.size) * *scale;
    let middle = whole * Vec3::new(*x, *y + size.y / 2.0, *z);
    let item = Item {
        position: (Vec3::from(model.item.position) + middle).into(),
        rotation: (whole * Quat::from_rotation_y(turn.to_radians())).to_array(),
        size: size.into(),
        ..model.item
    };
    PlacedModel { item, ..model.clone() }
}

fn triangles_of_shape(item: &Item) -> Vec<[Corner; 3]> {
    let turn = Quat::from_array(item.rotation);
    let middle = Vec3::from(item.position);
    let color = Vec3::from(item.color).extend(1.0);
    let corner = |(place, normal, uv): (Vec3, Vec3, Vec2)| Corner {
        place: middle + turn * place,
        normal: turn * normal,
        uv,
        color,
    };
    let quad = |[a, b, c, d]: [(Vec3, Vec3, Vec2); 4]| {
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
            // The two sides of `on_side` of `shape.wgsl`, the second one downwards.
            let sides = match normal.abs().max_position() {
                0 => (Vec3::Y, Vec3::Z),
                1 => (Vec3::Z, Vec3::X),
                _ => (Vec3::X, Vec3::Y),
            };
            quad(ends.map(|(x, y)| {
                let corner = normal + across * x + up * y;
                // An image is not seen in a mirror on the faces that look back.
                let right = corner.dot(sides.0) * normal.element_sum();
                let uv = Vec2::new(right, -corner.dot(sides.1)) / 2.0 + 0.5;
                (corner * size / 2.0, normal, uv)
            }))
        };
        return faces.flat_map(face).collect();
    }
    let at = |row, slice| round(item, (row, slice), (BANDS, SLICES));
    let patches = (0..BANDS).flat_map(|row| (0..SLICES).map(move |slice| (row, slice)));
    let patches = patches.flat_map(|(row, slice)| {
        quad([at(row, slice), at(row, slice + 1), at(row + 1, slice + 1), at(row + 1, slice)])
    });
    patches.filter(has_area).collect()
}

/// A corner of a ball or a capsule, from its middle, where it looks and its `uv`.
pub(crate) fn round(
    item: &Item,
    (row, slice): (u32, u32),
    (bands, slices): (u32, u32),
) -> (Vec3, Vec3, Vec2) {
    let size = Vec3::from(item.size);
    let half_side = if item.shape == Shape::Ball { 0.0 } else { (size.y - size.x).max(0.0) / 2.0 };
    let radii = Vec3::new(size.x, size.y - 2.0 * half_side, size.z) / 2.0;
    // The equator is there twice, once for each half.
    let is_top = row > bands / 2;
    let step = (if is_top { row - 1 } else { row }) as f32;
    let latitude = PI * (step / (bands - 1) as f32 - 0.5);
    let longitude = 2.0 * PI * (slice % slices) as f32 / slices as f32;
    let flat = latitude.cos();
    let way = Vec3::new(flat * longitude.sin(), latitude.sin(), flat * longitude.cos());
    let middle = Vec3::Y * if is_top { half_side } else { -half_side };
    let uv = Vec2::new(slice as f32 / slices as f32, 1.0 - step / (bands - 1) as f32);
    (middle + way * radii, (way / radii).normalize(), uv)
}

pub(crate) fn has_area([a, b, c]: &[Corner; 3]) -> bool {
    (b.place - a.place).cross(c.place - a.place).length_squared() > 0.0
}

/// What a bone does to what it carries, from where that is with the model at rest.
fn carried(frame: &Frame, models: &BTreeMap<String, Model>, on: Option<&OnBone>) -> Mat4 {
    let step = || {
        let on = on?;
        let placed = frame.models.iter().find(|it| it.item.id == on.model)?;
        let model = models.get(&placed.model)?;
        let step = model.rig.as_ref()?.carry(&on.bone, &layers_of(placed, frame))?;
        let place = place_of(model, placed);
        Some(place * step * place.inverse())
    };
    step().unwrap_or(Mat4::IDENTITY)
}

fn layers_of<'a>(placed: &'a PlacedModel, frame: &Frame) -> Vec<Layer<'a>> {
    let moments = placed.animation.as_ref().map(|it| it.moments(frame.tick)).unwrap_or_default();
    moments
        .iter()
        .map(|moment| Layer {
            animation: moment.name,
            seconds: moment.ticks * f64::from(frame.tick_seconds),
            repeats: !moment.once,
            weight: moment.weight,
        })
        .collect()
}

/// The triangles of each mesh, moved to `whole` and then by its material.
fn triangles_of_model(
    (model, placed): (&Model, &PlacedModel),
    frame: &Frame,
    (whole, bent): (Mat4, Option<&Bent<'_>>),
) -> Vec<Vec<[Corner; 3]>> {
    let layers = layers_of(placed, frame);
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
                let corner = Corner {
                    place: whole.transform_point3(place),
                    normal: whole.transform_vector3(normal).normalize_or_zero(),
                    uv: vertex.uv.into(),
                    color: Vec4::from_array(vertex.color.map(|it| f32::from(it) / 65535.0)) * tint,
                };
                bent.map_or(corner, |it| it.corner(corner))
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
