use std::collections::BTreeMap;
use std::ops::Range;

use forja_assets::{Alpha, Layer, Mesh, Model, Rig};
use glam::{Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::error::gpu;
use crate::frame::to_bytes;
use crate::lamp_shadows::{FACES, MAX_SHADOWS};
use crate::material::Materials;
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
    triangles: u64,
    parts: Vec<Part>,
    rig: Option<Rig>,
}

/// The triangles of one material.
struct Part {
    look: Look,
    material: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    /// The bones that each corner follows, in a model that has them.
    holds: Option<wgpu::Buffer>,
    indices: wgpu::Buffer,
    count: u32,
}

/// The models of one picture, ready to draw.
pub(crate) struct Prepared<'a> {
    places: wgpu::Buffer,
    bones: wgpu::BindGroup,
    /// Each model with where its places are in the buffer.
    solid: Vec<(&'a Loaded, Range<u32>)>,
    /// One by one from the farthest to the nearest, so that each shows what is behind.
    see_through: Vec<(&'a Loaded, Range<u32>)>,
    /// Middle and radius of the ball around each place.
    balls: Vec<(Vec3, f32)>,
}

impl Models {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let materials = Materials::new(device);
        let bones_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bones"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let groups = [Some(&views.layout), Some(materials.layout()), Some(&bones_layout)];
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("models"),
            bind_group_layouts: &groups,
            immediate_size: 0,
        });
        let source = concat!(include_str!("place.wgsl"), include_str!("model.wgsl"));
        let shader = Stage::compile(device, "models", source);
        let mut pipelines = BTreeMap::new();
        for stage in [Stage::Picture, Stage::Depth, Stage::Shadows] {
            for number in 0..8 {
                let is_set = |bit| number & bit != 0;
                let (is_see_through, is_double_sided) = (is_set(1), is_set(2));
                let look = Look { is_see_through, is_double_sided, has_bones: is_set(4) };
                let pipeline = create_pipeline(device, &layout, &shader, (stage, look));
                pipelines.insert((stage, look), pipeline);
            }
        }
        Self { materials, bones_layout, pipelines, loaded: BTreeMap::new() }
    }

    pub(crate) fn load(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        models: &BTreeMap<String, Model>,
    ) -> Result<(), RenderError> {
        let load = |model: &Model| {
            let materials = self.materials.upload(device, queue, model);
            let parts = model.meshes.iter().zip(materials);
            let has_bones = model.rig.is_some();
            let part = |(mesh, material)| Part::new((device, queue), mesh, material, has_bones);
            let parts = parts.map(part).collect();
            // Frees the copies of the textures that were made on the way to the graphics card.
            device.poll(wgpu::PollType::wait_indefinitely()).map_err(gpu)?;
            Ok(Loaded {
                bounds: model.bounds,
                triangles: model.triangles() as u64,
                parts,
                rig: model.rig.clone(),
            })
        };
        let loaded = models.iter().map(|(name, model)| Ok((name.clone(), load(model)?)));
        self.loaded = loaded.collect::<Result<_, RenderError>>()?;
        Ok(())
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
        let ball = (item.position.into(), lamp.reach);
        let near = frame.models.iter().filter(|it| do_touch(ball_of(it), ball));
        near.filter_map(|it| self.loaded.get(&it.model)).fold((0, 0), |(triangles, parts), it| {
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

    pub(crate) fn prepare(&self, device: &wgpu::Device, frame: &Frame) -> Prepared<'_> {
        let mut by_model: BTreeMap<&str, Vec<&PlacedModel>> = BTreeMap::new();
        for placed in &frame.models {
            by_model.entry(&placed.model).or_default().push(placed);
        }
        let mut bytes = Vec::new();
        let mut balls = Vec::new();
        // An empty buffer cannot be bound, so there is always one bone.
        let mut bones = bone_bytes(&[Mat4::IDENTITY]);
        let mut bone_count = 1_u32;
        let (mut solid, mut see_through) = (Vec::new(), Vec::new());
        let mut next = 0_u32;
        for (name, places) in by_model {
            let Some(loaded) = self.loaded.get(name) else { continue };
            let first = next;
            for placed in places {
                bytes.extend(place_bytes(placed, loaded));
                balls.push(ball_of(placed));
                bytes.extend(bone_count.to_le_bytes());
                if let Some(rig) = &loaded.rig {
                    let pose = pose_of(rig, placed, frame);
                    let count = u32::try_from(pose.len()).unwrap_or(u32::MAX);
                    bone_count = bone_count.saturating_add(count);
                    bones.extend(bone_bytes(&pose));
                }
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
            contents: &bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let bones = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bones"),
            contents: &bones,
            usage: wgpu::BufferUsages::STORAGE,
        });
        let bones = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bones"),
            layout: &self.bones_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: bones.as_entire_binding() }],
        });
        let see_through = see_through.into_iter().map(|(_, loaded, place)| (loaded, place));
        Prepared { places, bones, solid, see_through: see_through.collect(), balls }
    }

    /// The first group of bindings is already there. See-through parts cast no shadow. With a ball,
    /// only the models that touch it.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
        within: Option<(Vec3, f32)>,
    ) {
        if prepared.solid.is_empty() {
            return;
        }
        pass.set_bind_group(2, &prepared.bones, &[]);
        pass.set_vertex_buffer(1, prepared.places.slice(..));
        let lists = [(&prepared.solid, false), (&prepared.see_through, true)];
        for (list, is_see_through) in
            lists.into_iter().filter(|(_, it)| stage == Stage::Picture || !it)
        {
            for (loaded, places) in list {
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
                    let Some(ball) = within else {
                        pass.draw_indexed(0..part.count, 0, places.clone());
                        continue;
                    };
                    for place in places.clone().filter(|it| prepared.touches(*it, ball)) {
                        pass.draw_indexed(0..part.count, 0, place..place.saturating_add(1));
                    }
                }
            }
        }
    }
}

impl Prepared<'_> {
    fn touches(&self, place: u32, ball: (Vec3, f32)) -> bool {
        self.balls.get(place as usize).is_some_and(|it| do_touch(*it, ball))
    }
}

fn ball_of(placed: &PlacedModel) -> (Vec3, f32) {
    let across = Vec3::from(placed.item.size).length();
    // What moves may stretch out of its box.
    let radius = if placed.animation.is_some() { across } else { across / 2.0 };
    (placed.item.position.into(), radius)
}

fn do_touch(a: (Vec3, f32), b: (Vec3, f32)) -> bool {
    a.0.distance(b.0) <= a.1 + b.1
}

impl Loaded {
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
        mesh: &Mesh,
        material: wgpu::BindGroup,
        has_bones: bool,
    ) -> Self {
        let mut vertices = Vec::new();
        for vertex in &mesh.vertices {
            let numbers = vertex.position.to_array().into_iter().chain(vertex.normal.to_array());
            vertices.extend(numbers.chain(vertex.uv).flat_map(f32::to_le_bytes));
            vertices.extend(vertex.color.iter().flat_map(|channel| channel.to_le_bytes()));
        }
        let indices: Vec<u8> = mesh.indices.iter().flat_map(|index| index.to_le_bytes()).collect();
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
            count: u32::try_from(mesh.indices.len()).unwrap_or(u32::MAX),
        }
    }
}

/// The three rows that move a point of the model to its place, and the colour that multiplies it.
fn place_bytes(placed: &PlacedModel, loaded: &Loaded) -> Vec<u8> {
    let [low, high] = loaded.bounds;
    let scale = loaded.scale_in(placed.item.size);
    let turn = Quat::from_array(placed.item.rotation);
    let place = Mat4::from_scale_rotation_translation(
        Vec3::splat(scale),
        turn,
        Vec3::from(placed.item.position),
    );
    let place = place.mul_mat4(&Mat4::from_translation(-low.midpoint(high)));
    let [r, g, b] = placed.item.color;
    let rows = [place.row(0), place.row(1), place.row(2)].map(|row| row.to_array());
    to_bytes(&[rows.as_flattened(), &[r, g, b, 1.0]].concat())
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
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("models"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if look.has_bones { "vertex_with_bones" } else { "vertex" }),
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
