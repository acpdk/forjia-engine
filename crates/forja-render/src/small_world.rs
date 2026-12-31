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

use forja_assets::{Alpha, Model, Patches, Rig, Texture, TextureUse, Vertex, in_parallel};
use forja_schema::{Heights, Shape};
use glam::{Mat4, Quat, Vec3, Vec4};
use wgpu::util::DeviceExt;

use self::boxes::{Bounds, Node, boxes_around};
use self::images::{linear, mean};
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
/// Triangles in a picture that are made again, at most.
const MOVING: usize = 32_768;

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
    /// The copies of the last picture, which only change when the camera goes far.
    copies: RefCell<Option<(u64, Boxed)>>,
}

struct SmallModel {
    root: u32,
    bounds: Bounds,
    /// What has bones.
    bends: Option<Bends>,
}

/// Things with the boxes around them.
struct Boxed {
    nodes: Vec<Node>,
    bytes: Vec<u8>,
    count: u32,
}

struct Loaded {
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
    /// What moves a point of the model to its place, its colour, and its bones when it has them.
    Model(&'a str, Mat4, [f32; 3], Option<Pose<'a>>),
    /// What has another form in each picture.
    Sheet(Sheet),
}

struct Thing {
    bounds: Bounds,
    bytes: Vec<u8>,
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
            let shine = mean(material.metal_rough_texture, model);
            let glow = mean(material.emissive_texture, model).map(linear);
            // Without a layer for it, its mean is its colour.
            let has_mean = texture.is_none().then_some(material.base_texture).flatten();
            let mean_color = mean(has_mean, model).map(linear);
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
            let unlit = if material.unlit { 1.0 } else { 0.0 };
            self.materials.extend([
                material.metallic * shine[2],
                material.roughness * shine[1],
                sided,
                unlit,
            ]);
        }
        let mut corners = match land {
            Some(heights) => land_corners(heights, model.bounds),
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
        let materials: Vec<u32> = corners.iter().map(|it| it.1 + first_material).collect();
        let corners: Vec<[Vertex; 3]> = corners.into_iter().map(|it| it.0).collect();
        let (root, first) = (self.nodes.len() / 32, self.triangles.len() / (TRIANGLE_WORDS * 4));
        let whole = nodes[0].bounds;
        self.nodes.extend(nodes.iter().flat_map(|it| it.bytes(root as u32, first as u32)));
        let words = triangle_words(&corners, &materials, pose.as_deref());
        self.triangles.extend(words.as_flattened().as_flattened());
        let bends = pose.is_some().then(|| Bends::new(&corners, words, nodes));
        let model = SmallModel { root: root as u32, bounds: whole, bends };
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
            let numbers = to_bytes(&[&self.materials[..], &sheet].concat());
            Loaded {
                root: self.nodes.len() / 32,
                first: self.triangles.len() / (TRIANGLE_WORDS * 4),
                nodes: buffer(&self.nodes, MOVING * 32),
                triangles: buffer(&self.triangles, MOVING * TRIANGLE_WORDS * 4),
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

    /// What `mirrors.wgsl` reads for a picture with `things`, those that bend from the nearest on.
    pub(crate) fn prepare<'a>(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        things: impl Iterator<Item = Placed<'a>>,
        copies: Copies<'a>,
        lamps: u32,
    ) -> wgpu::BindGroup {
        let loaded = self.load(device, queue);
        let things: Vec<_> = things.collect();
        let bending: Vec<(&str, &Bends, &Pose<'_>)> = things
            .iter()
            .filter_map(|thing| {
                let Placed::Model(name, _, _, Some(pose)) = thing else { return None };
                Some((*name, self.models.get(*name)?.bends.as_ref()?, pose))
            })
            .take(BENDING)
            .collect();
        let moved = in_parallel(&bending, |(_, bends, pose)| bends.moved(&pose()));
        let Loaded { root, first, .. } = *loaded;
        let mut room = Room { queue, loaded, root, first, left: MOVING };
        // Where each one that bends is, for those of the same model.
        let mut bent: BTreeMap<&str, Vec<(u32, Bounds)>> = BTreeMap::new();
        for ((name, ..), (boxes, words)) in bending.iter().zip(moved) {
            let place = (boxes[0].bounds, room.write(&boxes, &words));
            if let (bounds, Some(root)) = place {
                bent.entry(name).or_default().push((root, bounds));
            }
        }
        let sheets =
            things.iter().map(|it| if let Placed::Sheet(it) = it { Some(it) } else { None });
        let sheets: Vec<&Sheet> = sheets.flatten().collect();
        let material = (self.materials.len() / 12) as u32;
        let made = in_parallel(&sheets, |it| sheet_words(it, material));
        let sheets: Vec<Thing> = sheets
            .iter()
            .zip(made)
            .filter_map(|(sheet, (boxes, words))| {
                let root = room.write(&boxes, &words)?;
                Some(of_model(Mat4::IDENTITY, sheet.color, boxes[0].bounds, root))
            })
            .collect();
        let mut turns: BTreeMap<&str, usize> = BTreeMap::new();
        let found = things.iter().filter_map(|thing| match thing {
            Placed::Sheet(_) => None,
            Placed::Shape(item) => Some(of_shape(item)),
            Placed::Model(name, place, color, pose) => {
                let model = self.models.get(*name)?;
                let bent = pose.as_ref().and_then(|_| bent.get(name));
                let turn = turns.entry(name).or_default();
                // The farther ones move as the nearer ones do.
                let own = bent.and_then(|it| it.get(*turn % it.len()));
                *turn += 1;
                let (root, bounds) = own.copied().unwrap_or((model.root, model.bounds));
                Some(of_model(*place, *color, bounds, root))
            }
        });
        let found = Boxed::new(found.chain(sheets).collect());
        let mut kept = self.copies.borrow_mut();
        if kept.as_ref().is_none_or(|it| it.0 != copies.0) {
            let all = (copies.1)().into_iter().filter_map(|(name, place, color)| {
                let model = self.models.get(name)?;
                Some(of_model(place, color, model.bounds, model.root))
            });
            *kept = Some((copies.0, Boxed::new(all.collect())));
        }
        let still = kept.as_ref().map(|it| &it.1);
        let (tops, bytes, count) = joined(still.into_iter().chain([&found]));
        let buffer = |contents: &[u8], usage| {
            let label = Some("small world");
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        let storage = wgpu::BufferUsages::STORAGE;
        let (tops, things) = (buffer(&tops, storage), buffer(&bytes, storage));
        let settings: Vec<u8> =
            [lamps, count, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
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

impl Room<'_> {
    /// Says where the first box is, if they fit.
    fn write(&mut self, boxes: &[Node], words: &[TriangleBytes]) -> Option<u32> {
        let (root, first) = (self.root as u32, self.first as u32);
        self.left = self.left.checked_sub(boxes.len().max(words.len()))?;
        let nodes: Vec<_> = boxes.iter().map(|it| it.bytes(root, first)).collect();
        self.queue.write_buffer(&self.loaded.nodes, u64::from(root) * 32, nodes.as_flattened());
        let start = u64::from(first) * TRIANGLE_WORDS as u64 * 4;
        self.queue.write_buffer(&self.loaded.triangles, start, words.as_flattened());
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
        let bytes = order.iter().flat_map(|it| &things[*it as usize].bytes).copied().collect();
        Self { nodes, bytes, count: things.len() as u32 }
    }
}

/// The boxes, the things and how many there are, of what stays and what moves: with both, one more box has
/// the two.
fn joined<'a>(all: impl Iterator<Item = &'a Boxed>) -> (Vec<u8>, Vec<u8>, u32) {
    let all: Vec<&Boxed> = all.filter(|it| it.count > 0).collect();
    let mut bytes = all.iter().map(|it| &it.bytes[..]).collect::<Vec<_>>().concat();
    bytes.resize(bytes.len().max(96), 0);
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
    thing(place, Bounds(-half, half), half.extend(kind), Vec3::from(item.color).extend(1.0), 0)
}

fn of_model(place: Mat4, color: [f32; 3], bounds: Bounds, root: u32) -> Thing {
    let scale = place.x_axis.truncate().length();
    thing(place, bounds, Vec3::ZERO.extend(3.0), Vec3::from(color).extend(scale), root)
}

fn thing(place: Mat4, Bounds(low, high): Bounds, half: Vec4, color: Vec4, root: u32) -> Thing {
    let back = place.inverse();
    let rows = [back.row(0), back.row(1), back.row(2), half, color];
    let mut bytes = to_bytes(&rows.map(|it| it.to_array()).concat());
    bytes.extend([root, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes));
    let size = (high - low) / 2.0;
    let around = Vec3::from([0, 1, 2].map(|row| place.row(row).truncate().abs().dot(size)));
    let middle = place.transform_point3(low.midpoint(high));
    Thing { bounds: Bounds(middle - around, middle + around), bytes }
}
