use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::hash::DefaultHasher;
use std::ops::Range;

use forja_assets::{Alpha, Layer, Mesh, Model, Patches, Rig};
use glam::{Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::detail::{Detail, Placed};
use crate::error::gpu;
use crate::frame::to_bytes;
use crate::lamp_shadows::{FACES, MAX_SHADOWS};
use crate::material::Materials;
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::things::{FieldPlace, Fields, Thing};
use crate::view::{Stage, Views};
use crate::{Frame, Item, PlacedLamp, PlacedModel, RenderError};

/// Most triangles of the models in one picture, counting each entity.
pub(crate) const MAX_PICTURE_TRIANGLES: u64 = 50_000_000;
/// Most materials of the models in one picture, counting each entity.
pub(crate) const MAX_PICTURE_PARTS: u64 = 100_000;
/// Most bones of the models in one picture, counting each entity.
pub(crate) const MAX_PICTURE_BONES: u64 = 1_000_000;
const BYTES_PER_VERTEX: u64 = 40;
const BYTES_PER_PLACE: u64 = 68;
const BYTES_PER_HOLD: u64 = 16;

/// Draws models that were loaded before.
pub(crate) struct Models {
    materials: Materials,
    bones_layout: wgpu::BindGroupLayout,
    pipelines: BTreeMap<(Stage, Look), wgpu::RenderPipeline>,
    loaded: BTreeMap<String, Loaded>,
    /// What light needs to know of the models from afar, and the same in the graphics card.
    fields: Fields,
    field_buffer: OnceCell<wgpu::Buffer>,
}

/// What needs a pipeline of its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Look {
    is_see_through: bool,
    is_double_sided: bool,
    has_bones: bool,
}

struct Loaded {
    bounds: [Vec3; 2],
    /// Middle and half the size of the box around what each bone moves, before it does.
    held: Vec<Option<[Vec3; 2]>>,
    triangles: u64,
    parts: Vec<Part>,
    rig: Option<Rig>,
    /// Nothing when light goes through it.
    field: Option<FieldPlace>,
}

/// The triangles of one material.
struct Part {
    look: Look,
    material: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    /// The bones that each corner follows, in a model that has them.
    holds: Option<wgpu::Buffer>,
    indices: wgpu::Buffer,
    detail: Detail,
}

/// The models of one picture, ready to draw.
pub(crate) struct Prepared<'a> {
    places: wgpu::Buffer,
    bones: wgpu::BindGroup,
    /// Each model with where its places are in the buffer.
    solid: Vec<(&'a Loaded, Range<u32>)>,
    /// One by one from the farthest to the nearest, so that each shows what is behind.
    see_through: Vec<(&'a Loaded, Range<u32>)>,
    /// What `places` has.
    things: Places,
    /// What moves a point of each model to its place.
    matrices: Vec<Mat4>,
    pub(crate) moves: Option<Moves>,
    /// The bones of each model that says which one it is.
    pub(crate) poses: Vec<(u64, Vec<u8>)>,
}

impl Models {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let materials = Materials::new(device);
        let bones_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bones"),
            entries: &[0, 1].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }),
        });
        let groups = [Some(&views.layout), Some(materials.layout()), Some(&bones_layout)];
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("models"),
            bind_group_layouts: &groups,
            immediate_size: 0,
        });
        let source = concat!(
            include_str!("moved.wgsl"),
            include_str!("place.wgsl"),
            include_str!("model.wgsl")
        );
        let shader = Stage::compile(device, "models", source);
        let mut pipelines = BTreeMap::new();
        for stage in [Stage::Picture, Stage::Room, Stage::Depth, Stage::Shadows, Stage::Moved] {
            for number in 0..8 {
                let is_set = |bit| number & bit != 0;
                let (is_see_through, is_double_sided) = (is_set(1), is_set(2));
                let look = Look { is_see_through, is_double_sided, has_bones: is_set(4) };
                let pipeline = create_pipeline(device, &layout, &shader, (stage, look));
                pipelines.insert((stage, look), pipeline);
            }
        }
        Self {
            materials,
            bones_layout,
            pipelines,
            loaded: BTreeMap::new(),
            fields: Fields::default(),
            field_buffer: OnceCell::new(),
        }
    }

    pub(crate) fn load(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        models: &BTreeMap<String, Model>,
    ) -> Result<(), RenderError> {
        let mut fields = Fields::default();
        let mut load = |model: &Model| {
            let materials = self.materials.upload(device, queue, model);
            let parts = model.meshes.iter().zip(model.patches()).zip(materials);
            let has_bones = model.rig.is_some();
            let part = |((mesh, patches), material)| {
                Part::new((device, queue), (mesh, patches), material, has_bones)
            };
            let parts = parts.map(part).collect();
            // Frees the copies of the textures that were made on the way to the graphics card.
            device.poll(wgpu::PollType::wait_indefinitely()).map_err(gpu)?;
            Ok(Loaded {
                bounds: model.bounds,
                held: held_by(model.rig.as_ref().map_or(0, Rig::size), &model.meshes),
                triangles: model.triangles() as u64,
                parts,
                rig: model.rig.clone(),
                // One that bends has no shape that lasts.
                field: model
                    .rig
                    .is_none()
                    .then(|| model.field())
                    .flatten()
                    .and_then(|it| fields.add(&it)),
            })
        };
        let loaded = models.iter().map(|(name, model)| Ok((name.clone(), load(model)?)));
        self.loaded = loaded.collect::<Result<_, RenderError>>()?;
        self.fields = fields;
        self.field_buffer = OnceCell::new();
        Ok(())
    }

    /// The models that stop light and send it back.
    pub(crate) fn things<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Thing> + 'a {
        frame.models.iter().filter_map(|placed| {
            let loaded = self.loaded.get(&placed.model)?;
            let place = place_of(placed, loaded);
            Some(Thing::of_model(place, placed.item.color, loaded.bounds, loaded.field?))
        })
    }

    /// The cells of all the models, for `things.wgsl`.
    pub(crate) fn fields(&self, device: &wgpu::Device) -> &wgpu::Buffer {
        self.field_buffer.get_or_init(|| {
            let bytes = &self.fields.bytes;
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("fields"),
                // An empty buffer cannot be bound.
                contents: if bytes.is_empty() { &[0; 8] } else { bytes },
                usage: wgpu::BufferUsages::STORAGE,
            })
        })
    }

    /// Refuses a picture that would keep the graphics card busy for too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        let (mut triangles, mut parts, mut bones) = (0_u64, 0_u64, 0_u64);
        for loaded in frame.models.iter().filter_map(|it| self.loaded.get(&it.model)) {
            triangles = triangles.saturating_add(loaded.triangles);
            parts = parts.saturating_add(loaded.parts.len() as u64);
            bones = bones.saturating_add(loaded.rig.as_ref().map_or(0, Rig::size) as u64);
        }
        // Each lamp with shadows draws again what is near it, for each of its sides.
        let mut of_lamps: Vec<(u64, u64)> = frame
            .lamps
            .iter()
            .filter(|it| it.lamp.shadows)
            .map(|it| self.work_near(frame, it))
            .collect();
        of_lamps.sort_unstable_by(|a, b| b.cmp(a));
        for (more_triangles, more_parts) in of_lamps.into_iter().take(MAX_SHADOWS) {
            triangles = triangles.saturating_add(more_triangles.saturating_mul(FACES as u64));
            parts = parts.saturating_add(more_parts.saturating_mul(FACES as u64));
        }
        let is_too_much = triangles > MAX_PICTURE_TRIANGLES
            || parts > MAX_PICTURE_PARTS
            || bones > MAX_PICTURE_BONES;
        if is_too_much { Err(RenderError::TooMuch) } else { Ok(()) }
    }

    /// Triangles and materials of what a lamp reaches.
    fn work_near(&self, frame: &Frame, PlacedLamp { lamp, item }: &PlacedLamp) -> (u64, u64) {
        let ball = Ball { middle: item.position.into(), radius: lamp.reach };
        let loaded = frame.models.iter().filter_map(|it| Some((it, self.loaded.get(&it.model)?)));
        let near = loaded.filter(|(placed, loaded)| loaded.ball_at_rest(placed).touches(ball));
        near.map(|(_, loaded)| loaded).fold((0, 0), |(triangles, parts), it| {
            let more = it.parts.len() as u64;
            (triangles.saturating_add(it.triangles), parts.saturating_add(more))
        })
    }

    /// The models that are not loaded.
    pub(crate) fn missing<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let missing = frame.models.iter().filter(|it| !self.loaded.contains_key(&it.model));
        missing.map(|it| it.item)
    }

    /// The box around each model. One that moves may leave its own, but hardly the ball with the
    /// diagonal of its shape at rest as radius, so its box is as large as that ball.
    pub(crate) fn boxes<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        frame.models.iter().map(|placed| {
            let loaded = self.loaded.get(&placed.model).filter(|it| it.rig.is_some());
            let Some(loaded) = loaded else { return placed.item };
            let [low, high] = loaded.bounds;
            let side = 2.0 * low.distance(high) * loaded.scale_in(placed.item.size);
            Item { size: [side; 3], ..placed.item }
        })
    }

    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        frame: &Frame,
        past: Option<&Past>,
    ) -> Prepared<'_> {
        let mut by_model: BTreeMap<&str, Vec<&PlacedModel>> = BTreeMap::new();
        for placed in &frame.models {
            by_model.entry(&placed.model).or_default().push(placed);
        }
        let (mut things, mut steps) = (Places::default(), Steps::default());
        let mut poses = Vec::new();
        let mut matrices = Vec::new();
        // An empty buffer cannot be bound, so there is always one bone.
        let mut bones = bone_bytes(&[Mat4::IDENTITY]);
        let mut last_bones = bones.clone();
        let mut bone_count = 1_u32;
        let (mut solid, mut see_through) = (Vec::new(), Vec::new());
        let mut next = 0_u32;
        for (name, places) in by_model {
            let Some(loaded) = self.loaded.get(name) else { continue };
            let first = next;
            for placed in places {
                let mut bytes = place_bytes(placed, loaded);
                bytes.extend(bone_count.to_le_bytes());
                let mut ball = loaded.ball_at_rest(placed);
                let mut mark = mark_of(name);
                let mut bends = false;
                if let Some(rig) = &loaded.rig {
                    let pose = pose_of(rig, placed, frame);
                    let count = u32::try_from(pose.len()).unwrap_or(u32::MAX);
                    bone_count = bone_count.saturating_add(count);
                    let pose_bytes = bone_bytes(&pose);
                    mark = mark_of((name, &pose_bytes));
                    let id = placed.item.id;
                    let last = past.and_then(|past| past.pose(id, &pose_bytes));
                    let last = last.unwrap_or(&pose_bytes);
                    bends = last != pose_bytes;
                    last_bones.extend(last);
                    bones.extend(&pose_bytes);
                    if id != 0 {
                        poses.push((id, pose_bytes));
                    }
                    ball = loaded.ball_of_pose(placed, &pose);
                }
                things.push(&bytes, ball, mark);
                steps.push(past, &placed.item, bends);
                matrices.push(place_of(placed, loaded));
                let after = next.saturating_add(1);
                if loaded.parts.iter().any(|part| part.look.is_see_through) {
                    see_through.push((frame.distance(placed.item.position), loaded, next..after));
                }
                next = after;
            }
            solid.push((loaded, first..next));
        }
        see_through.sort_by(|a, b| b.0.total_cmp(&a.0));
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("places of the models"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let [bones, last_bones] = [bones, last_bones].map(|contents| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("bones"),
                contents: &contents,
                usage: wgpu::BufferUsages::STORAGE,
            })
        });
        let bones = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bones"),
            layout: &self.bones_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: bones.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: last_bones.as_entire_binding() },
            ],
        });
        let see_through = see_through.into_iter().map(|(_, loaded, place)| (loaded, place));
        Prepared {
            places,
            bones,
            solid,
            see_through: see_through.collect(),
            things,
            matrices,
            moves: steps.finish(device),
            poses,
        }
    }

    /// The first group of bindings is already there. See-through parts cast no shadow. Only what
    /// is in `sight`.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
        sight: &Sight,
    ) {
        let moves = prepared.moves.as_ref().filter(|_| stage == Stage::Moved);
        if prepared.solid.is_empty() || (stage == Stage::Moved && moves.is_none()) {
            return;
        }
        pass.set_bind_group(2, &prepared.bones, &[]);
        pass.set_vertex_buffer(1, prepared.places.slice(..));
        if let Some(moves) = moves {
            pass.set_vertex_buffer(3, moves.buffer.slice(..));
        }
        let lists = [(&prepared.solid, false), (&prepared.see_through, true)];
        for (list, is_see_through) in lists.into_iter().filter(|(_, it)| stage.is_lit() || !it) {
            for (loaded, places) in list {
                let mut seen = prepared.things.seen(places.clone(), sight);
                if let Some(moves) = moves {
                    seen = moves.among(seen);
                }
                if seen.is_empty() {
                    continue;
                }
                let seen: Vec<_> = seen
                    .into_iter()
                    .flatten()
                    .filter_map(|it| prepared.whole(loaded, it))
                    .collect();
                let parts = loaded.parts.iter();
                for part in parts.filter(|part| part.look.is_see_through == is_see_through) {
                    let Some(pipeline) = self.pipelines.get(&(stage, part.look)) else { continue };
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(1, &part.material, &[]);
                    pass.set_vertex_buffer(0, part.vertices.slice(..));
                    if let Some(holds) = &part.holds {
                        pass.set_vertex_buffer(2, holds.slice(..));
                    }
                    pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
                    for (indices, places) in part.detail.choose(&seen, sight) {
                        for indices in indices {
                            pass.draw_indexed(indices, 0, places.clone());
                        }
                    }
                }
            }
        }
    }
}

impl Prepared<'_> {
    fn whole(&self, loaded: &Loaded, place: u32) -> Option<Placed> {
        let matrix = *self.matrices.get(place as usize)?;
        let moves = loaded.rig.is_some();
        Some(Placed { place, matrix, ball: self.things.ball(place)?, moves })
    }

    /// Adds to `hasher` every model in sight.
    pub(crate) fn mark(&self, sight: &Sight, hasher: &mut DefaultHasher) {
        self.things.mark(sight, hasher);
    }
}

impl Loaded {
    /// The ball around the model. One that moves may leave its shape at rest, but hardly the ball
    /// with its whole diagonal as radius.
    fn ball_at_rest(&self, placed: &PlacedModel) -> Ball {
        let [low, high] = self.bounds;
        let across = low.distance(high) * self.scale_in(placed.item.size);
        let radius = if self.rig.is_some() { across } else { across / 2.0 };
        Ball { middle: placed.item.position.into(), radius }
    }

    /// The ball around everything that the bones move. A corner that follows several is between the
    /// places where each one alone would put it.
    fn ball_of_pose(&self, placed: &PlacedModel, pose: &[Mat4]) -> Ball {
        let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        for (bone, held) in pose.iter().zip(&self.held) {
            let Some([middle, half]) = held else { continue };
            let middle = bone.transform_point3(*middle);
            let half = [0, 1, 2].map(|row| bone.row(row).truncate().abs().dot(*half));
            (low, high) = (low.min(middle - Vec3::from(half)), high.max(middle + Vec3::from(half)));
        }
        let radius = low.distance(high) / 2.0 * self.scale_in(placed.item.size);
        Ball { middle: place_of(placed, self).transform_point3(low.midpoint(high)), radius }
    }

    /// What the model is multiplied by to fit in `room`.
    fn scale_in(&self, room: [f32; 3]) -> f32 {
        let [low, high] = self.bounds;
        let (room, extent) = (Vec3::from(room), high - low);
        if self.rig.is_some() && extent.y > 0.0 {
            // The width of what moves changes with its pose, and arms held out would make it tiny.
            return room.y / extent.y;
        }
        // A flat model has no thickness to fit.
        let fits = room.to_array().into_iter().zip(extent.to_array());
        let fits = fits.filter(|(_, extent)| *extent > 0.0).map(|(room, extent)| room / extent);
        fits.fold(f32::INFINITY, f32::min)
    }
}

impl Part {
    fn new(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        (mesh, patches): (&Mesh, Patches),
        material: wgpu::BindGroup,
        has_bones: bool,
    ) -> Self {
        let (detail, indices) = Detail::new(mesh, patches);
        let mut vertices = Vec::new();
        for vertex in &mesh.vertices {
            let numbers = vertex.position.to_array().into_iter().chain(vertex.normal.to_array());
            vertices.extend(numbers.chain(vertex.uv).flat_map(f32::to_le_bytes));
            vertices.extend(vertex.color.iter().flat_map(|channel| channel.to_le_bytes()));
        }
        let buffer = |contents: &[u8], usage| {
            // `create_buffer_init` stops the program when there is no memory left.
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("model"),
                size: contents.len() as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, contents);
            buffer
        };
        let holds = mesh.vertices.iter().flat_map(|it| it.bones.into_iter().chain(it.weights));
        let holds = has_bones.then(|| holds.flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
        let look = Look {
            is_see_through: mesh.material.alpha == Alpha::Blend,
            is_double_sided: mesh.material.double_sided,
            has_bones,
        };
        Self {
            look,
            material,
            vertices: buffer(&vertices, wgpu::BufferUsages::VERTEX),
            holds: holds.map(|holds| buffer(&holds, wgpu::BufferUsages::VERTEX)),
            indices: buffer(&indices, wgpu::BufferUsages::INDEX),
            detail,
        }
    }
}

/// The three rows that move a point of the model to its place, and the colour that multiplies it.
fn place_bytes(placed: &PlacedModel, loaded: &Loaded) -> Vec<u8> {
    let place = place_of(placed, loaded);
    let [r, g, b] = placed.item.color;
    let rows = [place.row(0), place.row(1), place.row(2)].map(|row| row.to_array());
    to_bytes(&[rows.as_flattened(), &[r, g, b, 1.0]].concat())
}

/// Moves a point of the model to its place.
fn place_of(placed: &PlacedModel, loaded: &Loaded) -> Mat4 {
    let [low, high] = loaded.bounds;
    let scale = Vec3::splat(loaded.scale_in(placed.item.size));
    let turn = Quat::from_array(placed.item.rotation);
    let place = Mat4::from_scale_rotation_translation(scale, turn, placed.item.position.into());
    place.mul_mat4(&Mat4::from_translation(-low.midpoint(high)))
}

/// What each of the `count` bones of a model holds, as [`Loaded::held`].
fn held_by(count: usize, meshes: &[Mesh]) -> Vec<Option<[Vec3; 2]>> {
    let mut boxes = vec![[Vec3::INFINITY, Vec3::NEG_INFINITY]; count];
    for vertex in meshes.iter().flat_map(|mesh| &mesh.vertices) {
        for (bone, _) in vertex.bones.iter().zip(vertex.weights).filter(|(_, weight)| *weight > 0) {
            if let Some([low, high]) = boxes.get_mut(usize::from(*bone)) {
                (*low, *high) = (low.min(vertex.position), high.max(vertex.position));
            }
        }
    }
    let held = |[low, high]: [Vec3; 2]| {
        low.cmple(high).all().then_some([low.midpoint(high), (high - low) / 2.0])
    };
    boxes.into_iter().map(held).collect()
}

/// The matrices of a model at the moment of `frame`.
fn pose_of(rig: &Rig, placed: &PlacedModel, frame: &Frame) -> Vec<Mat4> {
    let moments = placed.animation.as_ref().map(|it| it.moments(frame.tick)).unwrap_or_default();
    let layers = moments.iter().map(|moment| Layer {
        animation: moment.name,
        seconds: moment.ticks * f64::from(frame.tick_seconds),
        repeats: !moment.once,
        weight: moment.weight,
    });
    rig.pose(&layers.collect::<Vec<_>>())
}

/// The three rows of each bone.
fn bone_bytes(bones: &[Mat4]) -> Vec<u8> {
    let rows = bones.iter().flat_map(|bone| [bone.row(0), bone.row(1), bone.row(2)]);
    to_bytes(rows.map(|row| row.to_array()).collect::<Vec<_>>().as_flattened())
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    (stage, look): (Stage, Look),
) -> wgpu::RenderPipeline {
    let vertex =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm16x4];
    let place = wgpu::vertex_attr_array![
        4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Uint32];
    let hold = wgpu::vertex_attr_array![9 => Uint16x4, 10 => Unorm16x4];
    let buffer = |array_stride, step_mode, attributes| {
        Some(wgpu::VertexBufferLayout { array_stride, step_mode, attributes })
    };
    let targets = stage.targets(look.is_see_through.then_some(wgpu::BlendState::ALPHA_BLENDING));
    let mut buffers = vec![
        buffer(BYTES_PER_VERTEX, wgpu::VertexStepMode::Vertex, &vertex[..]),
        buffer(BYTES_PER_PLACE, wgpu::VertexStepMode::Instance, &place),
    ];
    if look.has_bones {
        buffers.push(buffer(BYTES_PER_HOLD, wgpu::VertexStepMode::Vertex, &hold));
    }
    if stage == Stage::Moved {
        buffers.resize(3, None);
        buffers.push(Some(Moves::LAYOUT));
    }
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("models"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(match (look.has_bones, stage) {
                (true, Stage::Moved) => "vertex_with_bones_moved",
                (true, _) => "vertex_with_bones",
                (false, _) => stage.vertex_entry_point(),
            }),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: (!look.is_double_sided).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: stage.depth(!look.is_see_through),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
