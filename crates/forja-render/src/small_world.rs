//! A light copy of the whole scene, only for what shines: few triangles for each model, with a small
//! texture, and the shapes as they are. The rays of `small_world.wgsl` find in it also what the picture does
//! not show, on any graphics card.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "its lists are all made here"
)]

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

use forja_assets::{
    Alpha, Material, Model, Patches, Rig, Texture, TextureUse, Vertex, Wrap, in_parallel,
};
use forja_schema::{Heights, Shape};
use glam::{Mat4, Quat, Vec3, Vec4};
use wgpu::util::DeviceExt;

use self::boxes::{Bounds, Node, boxes_around};
use self::images::mean;
use self::sheets::Sheet;
pub(crate) use self::sheets::{of_cloth, of_hair};
use self::triangles::{
    Bends, TRIANGLE_WORDS, TriangleBytes, bent, land_corners, sheet_words, simple_corners, simpler,
    triangle_words,
};
use crate::Item;
use crate::frame::to_bytes;

mod boxes;
mod images;
mod sheets;
mod triangles;

/// Layers of the list of textures, as the universal level allows.
const MOST_TEXTURES: usize = 256;
/// Models in a picture that bend as they are seen. The farther ones move as one of these.
const BENDING: usize = 16;
/// The nearest of them move in every picture, and the others once in so many.
const ALWAYS: usize = 3;
const TURNS: usize = 4;
/// Triangles of cloth and hair in a picture, at most.
pub(crate) const SHEET_TRIANGLES: usize = 16_384;

/// Of a `Thing` in `small_world.wgsl`.
const THING_BYTES: usize = 96;

/// All that was loaded.
#[derive(Default)]
pub(crate) struct SmallWorld {
    models: BTreeMap<String, SmallModel>,
    nodes: Vec<u8>,
    triangles: Vec<u8>,
    materials: Vec<f32>,
    /// The place of each texture, by its address.
    places: BTreeMap<usize, usize>,
    textures: Vec<Arc<Texture>>,
    loaded: OnceCell<Loaded>,
    still: RefCell<Still>,
    slots: RefCell<Slots>,
}

/// The places of the models that bend, which they keep from one picture to the next.
#[derive(Default)]
struct Slots {
    all: [Option<Slot>; BENDING],
    turn: usize,
}

struct Slot {
    id: u64,
    model: String,
    bounds: Bounds,
}

impl Slots {
    /// The place of each of `wanted`, at most [`BENDING`] from the nearest on, and whether it moves in this
    /// picture.
    fn choose(&mut self, wanted: &[(u64, &str)], is_alone: bool) -> Vec<(usize, bool)> {
        self.turn = (self.turn + 1) % TURNS;
        let is_of = |slot: &Slot, (id, name): (u64, &str)| slot.id == id && slot.model == name;
        for slot in &mut self.all {
            *slot = slot.take().filter(|slot| wanted.iter().any(|it| is_of(slot, *it)));
        }
        let mut places = Vec::new();
        for (index, &(id, name)) in wanted.iter().enumerate() {
            let own = |it: &Option<Slot>| it.as_ref().is_some_and(|it| is_of(it, (id, name)));
            if let Some(place) = self.all.iter().position(own) {
                places.push((place, is_alone || index < ALWAYS || place % TURNS == self.turn));
            } else if let Some(place) = self.all.iter().position(Option::is_none) {
                let model = name.to_owned();
                self.all[place] = Some(Slot { id, model, bounds: Bounds::NONE });
                places.push((place, true));
            }
        }
        places
    }
}

struct SmallModel {
    root: u32,
    /// How far its triangles may be from the real ones, in metres of the model.
    mistake: f32,
    bounds: Bounds,
    /// What has bones.
    bends: Option<Bends>,
}

/// What stays where it was in the last picture, and the copies, which only change when the camera goes far.
#[derive(Default)]
struct Still {
    mark: Option<u64>,
    /// The things of the last picture in their order, and whether each one moved since they are so many.
    things: Vec<(Thing, bool)>,
    boxed: Boxed,
}

/// Things with the boxes around them.
#[derive(Default)]
struct Boxed {
    nodes: Vec<Node>,
    bytes: Vec<u8>,
    count: u32,
}

struct Loaded {
    /// How many boxes, or triangles, the largest model that bends has.
    slot: usize,
    /// How many boxes and triangles never change. Those of each picture go after them.
    root: usize,
    first: usize,
    nodes: wgpu::Buffer,
    triangles: wgpu::Buffer,
    materials: wgpu::Buffer,
    textures: wgpu::TextureView,
    sampler: wgpu::Sampler,
    layout: wgpu::BindGroupLayout,
}

/// Says where the bones of a model are, only when somebody asks.
pub(crate) type Pose<'a> = Box<dyn Fn() -> Vec<Mat4> + Sync + 'a>;
/// Copies of models that stay where they are: a number that changes with them, and who says what they are.
pub(crate) type Copies<'a> = (u64, Box<dyn Fn() -> Vec<(&'a str, Mat4, [f32; 3])> + 'a>);

/// A thing of the picture.
pub(crate) enum Placed<'a> {
    Shape(Item),
    /// What moves a point of the model to its place, its colour, and when it has bones, which thing it
    /// is and where they are.
    Model(&'a str, Mat4, [f32; 3], Option<(u64, Pose<'a>)>),
    /// What has another form in each picture.
    Sheet(Sheet),
}

#[derive(Clone)]
struct Thing {
    bounds: Bounds,
    bytes: [u8; THING_BYTES],
}

impl SmallWorld {
    pub(crate) fn add(
        &mut self,
        name: &str,
        model: &Model,
        patches: &[Patches],
        land: Option<&Heights>,
    ) {
        let first_material = (self.materials.len() / 12) as u32;
        for mesh in &model.meshes {
            let material = &mesh.material;
            let texture = material.base_texture.and_then(|it| self.texture(it, model));
            let shine = mean(material.metal_rough_texture, model, false);
            let glow = mean(material.emissive_texture, model, true);
            // Without a layer for it, its mean is its colour.
            let has_mean = texture.is_none().then_some(material.base_texture).flatten();
            let mean_color = mean(has_mean, model, true);
            let [red, green, blue] = [0, 1, 2].map(|it| material.base_color[it] * mean_color[it]);
            let cutoff = match material.alpha {
                Alpha::Opaque => 0.0,
                Alpha::Mask(cutoff) => cutoff,
                // Rays go through what is see-through.
                Alpha::Blend => 2.0,
            };
            let layer = texture.map_or(-1.0, |it| it as f32);
            let emissive = Vec3::from(material.emissive) * Vec3::from_slice(&glow[..3]);
            let sided = if material.double_sided { 1.0 } else { 0.0 };
            self.materials.extend([red, green, blue, layer]);
            self.materials.extend(emissive.extend(cutoff).to_array());
            self.materials.extend([
                material.metallic * shine[2],
                material.roughness * shine[1],
                sided,
                looks_of(material),
            ]);
        }
        let (mut corners, mistake) = match land {
            Some(heights) => (land_corners(heights, model.bounds), 0.0),
            None => simpler(simple_corners(model, patches)),
        };
        if corners.is_empty() {
            return;
        }
        let bones = model.rig.as_ref().filter(|rig| rig.has_bones() || rig.bones() > 0);
        let pose = bones.map(|rig: &Rig| rig.pose(&[]));
        let placed = |it: &[Vertex; 3]| it.map(|it| bent(&it, pose.as_deref()).0);
        let bounds: Vec<Bounds> = corners.iter().map(|it| Bounds::around(placed(&it.0))).collect();
        let (nodes, order) = boxes_around(&bounds);
        corners = order.iter().map(|it| corners[*it as usize]).collect();
        let stops = |mesh: u32| {
            let mesh = model.meshes.get(mesh as usize);
            let texture = mesh.and_then(|it| it.material.base_texture);
            texture.is_some_and(|it| it.wrap_u == Wrap::Clamp || it.wrap_v == Wrap::Clamp)
        };
        let materials: Vec<(u32, bool)> =
            corners.iter().map(|it| (it.1 + first_material, stops(it.1))).collect();
        let corners: Vec<[Vertex; 3]> = corners.into_iter().map(|it| it.0).collect();
        let (root, first) = (self.nodes.len() / 32, self.triangles.len() / (TRIANGLE_WORDS * 4));
        let whole = nodes[0].bounds;
        self.nodes.extend(nodes.iter().flat_map(|it| it.bytes(root as u32, first as u32)));
        let words = triangle_words(&corners, &materials, pose.as_deref());
        self.triangles.extend(words.as_flattened().as_flattened());
        let bends = pose.is_some().then(|| Bends::new(&corners, words, nodes));
        let model = SmallModel { root: root as u32, mistake, bounds: whole, bends };
        self.models.insert(name.to_owned(), model);
    }

    fn texture(&mut self, wanted: TextureUse, model: &Model) -> Option<usize> {
        let texture = model.textures.get(wanted.index)?;
        let place = Arc::as_ptr(texture).addr();
        if let Some(found) = self.places.get(&place) {
            return Some(*found);
        }
        if self.textures.len() >= MOST_TEXTURES {
            return None;
        }
        self.places.insert(place, self.textures.len());
        self.textures.push(texture.clone());
        Some(self.textures.len() - 1)
    }

    /// Gives it all to the graphics card and frees what was only for that.
    pub(crate) fn finish(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.load(device, queue);
        (self.nodes, self.triangles) = (Vec::new(), Vec::new());
        (self.places, self.textures) = (BTreeMap::new(), Vec::new());
    }

    fn load(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> &Loaded {
        self.loaded.get_or_init(|| {
            // What is white and matt, for sheets.
            let sheet = [1.0, 1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.9, 1.0, 0.0];
            let buffer = |bytes: &[u8], more: usize| {
                let size = (bytes.len() + more).max(64) as u64;
                let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
                let label = Some("small world");
                let descriptor =
                    wgpu::BufferDescriptor { label, size, usage, mapped_at_creation: false };
                let buffer = device.create_buffer(&descriptor);
                queue.write_buffer(&buffer, 0, bytes);
                buffer
            };
            let bends = self.models.values().filter_map(|it| it.bends.as_ref());
            let slot = bends.map(Bends::most).max().unwrap_or(0);
            let more = BENDING * slot + SHEET_TRIANGLES;
            let numbers = to_bytes(&[&self.materials[..], &sheet].concat());
            Loaded {
                slot,
                root: self.nodes.len() / 32,
                first: self.triangles.len() / (TRIANGLE_WORDS * 4),
                nodes: buffer(&self.nodes, more * 32),
                triangles: buffer(&self.triangles, more * TRIANGLE_WORDS * 4),
                materials: buffer(&numbers, 0),
                textures: images::upload(device, queue, &self.textures),
                sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("small world"),
                    address_mode_u: wgpu::AddressMode::Repeat,
                    address_mode_v: wgpu::AddressMode::Repeat,
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    mipmap_filter: wgpu::MipmapFilterMode::Linear,
                    ..Default::default()
                }),
                layout: layout(device),
            }
        })
    }

    /// Bends the nearest of `things` and says where they are, by model. In one picture only some of those
    /// that are not the first ones move, unless it is alone.
    fn bend<'a>(
        &self,
        (queue, loaded): (&wgpu::Queue, &Loaded),
        things: &'a [Placed<'_>],
        is_alone: bool,
    ) -> BTreeMap<&'a str, Vec<(u32, Bounds)>> {
        let bending = things.iter().filter_map(|thing| {
            let Placed::Model(name, _, _, Some((id, pose))) = thing else { return None };
            Some(((*id, *name), self.models.get(*name)?.bends.as_ref()?, pose))
        });
        let bending: Vec<_> = bending.take(BENDING).collect();
        let mut slots = self.slots.borrow_mut();
        let names: Vec<_> = bending.iter().map(|it| it.0).collect();
        let places = slots.choose(&names, is_alone);
        let both = bending.iter().zip(&places);
        let moving =
            both.filter_map(|((_, bends, pose), it)| it.1.then_some((it.0, *bends, *pose)));
        let moving: Vec<_> = moving.collect();
        let moved = in_parallel(&moving, |(_, bends, pose)| bends.moved(&pose()));
        for ((place, ..), (boxes, words)) in moving.iter().zip(moved) {
            let after = place * loaded.slot;
            let [root, first] = [loaded.root + after, loaded.first + after];
            loaded.write(queue, (root, &boxes), (first, &words));
            if let Some(slot) = &mut slots.all[*place] {
                slot.bounds = boxes[0].bounds;
            }
        }
        let mut found: BTreeMap<&str, Vec<_>> = BTreeMap::new();
        for ((_, name), (place, _)) in names.into_iter().zip(places) {
            let bounds = slots.all[place].as_ref().map_or(Bounds::NONE, |it| it.bounds);
            let root = (loaded.root + place * loaded.slot) as u32;
            found.entry(name).or_default().push((root, bounds));
        }
        found
    }

    /// The cloth and the hair, as many as fit.
    fn sheets(
        &self,
        (queue, loaded): (&wgpu::Queue, &Loaded),
        things: &[Placed<'_>],
    ) -> Vec<Thing> {
        let before = BENDING * loaded.slot;
        let (root, first) = (loaded.root + before, loaded.first + before);
        let mut room = Room { queue, loaded, root, first, left: SHEET_TRIANGLES };
        let sheets =
            things.iter().filter_map(|it| if let Placed::Sheet(it) = it { Some(it) } else { None });
        let sheets: Vec<&Sheet> = sheets.collect();
        let material = (self.materials.len() / 12) as u32;
        let made = in_parallel(&sheets, |it| sheet_words(it, material));
        let written = sheets.iter().zip(made).filter_map(|(sheet, (boxes, words))| {
            let root = room.write(&boxes, &words)?;
            Some(of_model(Mat4::IDENTITY, sheet.color, boxes[0].bounds, (root, 0.0)))
        });
        written.collect()
    }

    /// Keeps the boxes around the `copies` and those of `things` that stay where they were, and gives back the
    /// others.
    fn settle(&self, things: Vec<Thing>, (mark, copies): Copies<'_>) -> Vec<Thing> {
        let mut still = self.still.borrow_mut();
        let mut is_new = still.mark != Some(mark);
        if still.things.len() == things.len() {
            for ((last, moves), now) in still.things.iter_mut().zip(&things) {
                let is_same = last.bytes == now.bytes;
                is_new |= !is_same && !*moves;
                *moves |= !is_same;
            }
        } else {
            is_new = true;
            still.things = things.iter().map(|it| (it.clone(), false)).collect();
        }
        if is_new {
            let copies = copies().into_iter().filter_map(|(name, place, color)| {
                let model = self.models.get(name)?;
                Some(of_model(place, color, model.bounds, (model.root, model.mistake)))
            });
            let some = still.things.iter().filter(|it| !it.1).map(|it| it.0.clone());
            still.boxed = Boxed::new(some.chain(copies).collect());
            still.mark = Some(mark);
        }
        things.into_iter().zip(&still.things).filter(|(_, it)| it.1).map(|it| it.0).collect()
    }

    /// What `mirrors.wgsl` reads for a picture with `things`, those that bend from the nearest on. The picture
    /// may have flat drawings, and one that is alone needs all of it now.
    pub(crate) fn prepare<'a>(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        things: impl Iterator<Item = Placed<'a>>,
        copies: Copies<'a>,
        (lamps, has_flat, is_alone): (u32, bool, bool),
    ) -> wgpu::BindGroup {
        let loaded = self.load(device, queue);
        let things: Vec<_> = things.collect();
        let bent = self.bend((queue, loaded), &things, is_alone);
        let mut moving = self.sheets((queue, loaded), &things);
        let mut others = Vec::new();
        let mut turns: BTreeMap<&str, usize> = BTreeMap::new();
        for thing in &things {
            match thing {
                Placed::Sheet(_) => {}
                Placed::Shape(item) => others.push(of_shape(item)),
                Placed::Model(name, place, color, pose) => {
                    let Some(model) = self.models.get(*name) else { continue };
                    let Some(bent) = pose.as_ref().and_then(|_| bent.get(name)) else {
                        let root = (model.root, model.mistake);
                        others.push(of_model(*place, *color, model.bounds, root));
                        continue;
                    };
                    // The farther ones move as the nearer ones do.
                    let turn = turns.entry(name).or_default();
                    let (root, bounds) = bent[*turn % bent.len()];
                    *turn += 1;
                    moving.push(of_model(*place, *color, bounds, (root, model.mistake)));
                }
            }
        }
        moving.extend(self.settle(others, copies));
        let still = self.still.borrow();
        let (tops, bytes, count) = joined([&still.boxed, &Boxed::new(moving)].into_iter());
        let buffer = |contents: &[u8], usage| {
            let label = Some("small world");
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        let storage = wgpu::BufferUsages::STORAGE;
        let (tops, things) = (buffer(&tops, storage), buffer(&bytes, storage));
        let settings: Vec<u8> =
            [lamps, count, u32::from(has_flat), 0].into_iter().flat_map(u32::to_le_bytes).collect();
        let settings = buffer(&settings, wgpu::BufferUsages::UNIFORM);
        let resources = [
            settings.as_entire_binding(),
            tops.as_entire_binding(),
            things.as_entire_binding(),
            loaded.nodes.as_entire_binding(),
            loaded.triangles.as_entire_binding(),
            loaded.materials.as_entire_binding(),
            wgpu::BindingResource::TextureView(&loaded.textures),
            wgpu::BindingResource::Sampler(&loaded.sampler),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("small world"),
            layout: &loaded.layout,
            entries: &entries,
        })
    }
}

/// Where what is made for each picture is written.
struct Room<'a> {
    queue: &'a wgpu::Queue,
    loaded: &'a Loaded,
    root: usize,
    first: usize,
    /// How many boxes, or triangles, still fit.
    left: usize,
}

impl Loaded {
    /// Writes boxes from the place `root` on, and their triangles from `first` on.
    fn write(
        &self,
        queue: &wgpu::Queue,
        (root, boxes): (usize, &[Node]),
        (first, words): (usize, &[TriangleBytes]),
    ) {
        let bytes = |it: &Node| it.bytes(root as u32, first as u32);
        let nodes: Vec<_> = boxes.iter().map(bytes).collect();
        queue.write_buffer(&self.nodes, root as u64 * 32, nodes.as_flattened());
        let start = first as u64 * TRIANGLE_WORDS as u64 * 4;
        queue.write_buffer(&self.triangles, start, words.as_flattened());
    }
}

impl Room<'_> {
    /// Says where the first box is, if they fit.
    fn write(&mut self, boxes: &[Node], words: &[TriangleBytes]) -> Option<u32> {
        let root = self.root as u32;
        self.left = self.left.checked_sub(boxes.len().max(words.len()))?;
        self.loaded.write(self.queue, (self.root, boxes), (self.first, words));
        self.root += boxes.len();
        self.first += words.len();
        Some(root)
    }
}

pub(crate) fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let buffer =
        |ty| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
    let list = buffer(wgpu::BufferBindingType::Storage { read_only: true });
    let kinds = [
        buffer(wgpu::BufferBindingType::Uniform),
        list,
        list,
        list,
        list,
        list,
        wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
    ];
    let entries: Vec<_> = (0..)
        .zip(kinds)
        .map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("small world"),
        entries: &entries,
    })
}

impl Boxed {
    fn new(mut things: Vec<Thing>) -> Self {
        things.retain(|it| it.bounds.0.is_finite() && it.bounds.1.is_finite());
        let bounds: Vec<Bounds> = things.iter().map(|it| it.bounds).collect();
        let (nodes, order) = boxes_around(&bounds);
        let bytes = order.iter().flat_map(|it| things[*it as usize].bytes).collect();
        Self { nodes, bytes, count: things.len() as u32 }
    }
}

/// The boxes, the things and how many there are, of what stays and what moves: with both, one more box has
/// the two.
fn joined<'a>(all: impl Iterator<Item = &'a Boxed>) -> (Vec<u8>, Vec<u8>, u32) {
    let all: Vec<&Boxed> = all.filter(|it| it.count > 0).collect();
    let mut bytes = all.iter().map(|it| &it.bytes[..]).collect::<Vec<_>>().concat();
    bytes.resize(bytes.len().max(THING_BYTES), 0);
    let tops = match all[..] {
        [a, b] => {
            let whole = a.nodes[0].bounds.with(b.nodes[0].bounds);
            let mut tops = Node { bounds: whole, first: 1, count: 0 }.bytes(0, 0).to_vec();
            let after = a.nodes.len() as u32 + 1;
            tops.extend(a.nodes[0].bytes(2, 0));
            tops.extend(b.nodes[0].bytes(after, a.count));
            tops.extend(a.nodes[1..].iter().flat_map(|it| it.bytes(2, 0)));
            tops.extend(b.nodes[1..].iter().flat_map(|it| it.bytes(after, a.count)));
            tops
        }
        [one] => one.nodes.iter().flat_map(|it| it.bytes(0, 0)).collect(),
        _ => vec![0; 32],
    };
    (tops, bytes, all.iter().map(|it| it.count).sum())
}

fn of_shape(item: &Item) -> Thing {
    let kind = match item.shape {
        Shape::Box => 0.0,
        Shape::Ball => 1.0,
        Shape::Capsule => 2.0,
    };
    let half = Vec3::from(item.size) / 2.0;
    let turn = Quat::from_array(item.rotation);
    let place = Mat4::from_rotation_translation(turn, item.position.into());
    thing(
        place,
        Bounds(-half, half),
        half.extend(kind),
        Vec3::from(item.color).extend(1.0),
        (0, 0.0),
    )
}

/// Its first box and how far its triangles may be from the real ones come together.
fn of_model(place: Mat4, color: [f32; 3], bounds: Bounds, (root, mistake): (u32, f32)) -> Thing {
    let scale = place.x_axis.truncate().length();
    thing(
        place,
        bounds,
        Vec3::ZERO.extend(3.0),
        Vec3::from(color).extend(scale),
        (root, mistake * scale),
    )
}

fn thing(
    place: Mat4,
    Bounds(low, high): Bounds,
    half: Vec4,
    color: Vec4,
    (root, mistake): (u32, f32),
) -> Thing {
    let back = place.inverse();
    let rows = [back.row(0), back.row(1), back.row(2), half, color];
    let words = to_bytes(&rows.map(|it| it.to_array()).concat());
    let mut bytes = [0; THING_BYTES];
    bytes[..80].copy_from_slice(&words);
    bytes[80..84].copy_from_slice(&root.to_le_bytes());
    bytes[84..88].copy_from_slice(&mistake.to_le_bytes());
    // Without a size nothing is left of it.
    if !back.is_finite() {
        return Thing { bounds: Bounds::NONE, bytes };
    }
    let size = (high - low) / 2.0;
    let around = Vec3::from([0, 1, 2].map(|row| place.row(row).truncate().abs().dot(size)));
    let middle = place.transform_point3(low.midpoint(high));
    Thing { bounds: Bounds(middle - around, middle + around), bytes }
}

/// Whether a material takes no light and how its texture goes on, as `Skin` of `small_world.wgsl` says.
fn looks_of(material: &Material) -> f32 {
    let number = |wrap: Wrap| match wrap {
        Wrap::Repeat => 0.0,
        Wrap::Mirror => 2.0,
        Wrap::Clamp => 4.0,
    };
    let texture = material.base_texture;
    let [across, down] = texture.map_or([0.0; 2], |it| [number(it.wrap_u), number(it.wrap_v)]);
    f32::from(u8::from(material.unlit)) + across + down * 4.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_is_far_moves_in_turns_and_whoever_arrives_moves_at_once() {
        let mut slots = Slots::default();
        let mut crowd: Vec<(u64, &str)> = (0..10).map(|it| (it, "person")).collect();
        assert!(slots.choose(&crowd, false).iter().all(|it| it.1));
        let mut times = [0; 10];
        for _ in 0..TURNS {
            for (index, (_, moves)) in slots.choose(&crowd, false).into_iter().enumerate() {
                times[index] += usize::from(moves);
            }
        }
        assert_eq!(times, [4, 4, 4, 1, 1, 1, 1, 1, 1, 1]);
        assert!(slots.choose(&crowd, true).iter().all(|it| it.1));
        let before = slots.choose(&crowd, false);
        crowd[8] = (90, "person");
        let after = slots.choose(&crowd, false);
        assert_eq!(after[8], (before[8].0, true));
        assert_eq!(after[5].0, before[5].0);
    }
}
