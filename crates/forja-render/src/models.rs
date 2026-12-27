use std::collections::BTreeMap;
use std::ops::Range;

use forja_assets::{Alpha, Mesh, Model};
use glam::{Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::error::gpu;
use crate::frame::to_bytes;
use crate::material::Materials;
use crate::painter::DEPTH;
use crate::{Frame, Item, PlacedModel, RenderError};

/// Most triangles of the models in one picture, counting each entity.
pub(crate) const MAX_PICTURE_TRIANGLES: u64 = 50_000_000;
/// Most materials of the models in one picture, counting each entity.
pub(crate) const MAX_PICTURE_PARTS: u64 = 100_000;
const BYTES_PER_VERTEX: u64 = 40;
const BYTES_PER_PLACE: u64 = 64;

/// Draws models that were loaded before.
pub(crate) struct Models {
    materials: Materials,
    camera_layout: wgpu::BindGroupLayout,
    pipelines: BTreeMap<Look, wgpu::RenderPipeline>,
    loaded: BTreeMap<String, Loaded>,
}

/// What needs a pipeline of its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Look {
    is_see_through: bool,
    is_double_sided: bool,
}

struct Loaded {
    bounds: [Vec3; 2],
    triangles: u64,
    parts: Vec<Part>,
}

/// The triangles of one material.
struct Part {
    look: Look,
    material: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

/// The models of one picture, ready to draw.
pub(crate) struct Prepared<'a> {
    camera: wgpu::BindGroup,
    places: wgpu::Buffer,
    /// Each model with where its places are in the buffer.
    solid: Vec<(&'a Loaded, Range<u32>)>,
    /// One by one from the farthest to the nearest, so that each shows what is behind.
    see_through: Vec<(&'a Loaded, Range<u32>)>,
}

impl Models {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let materials = Materials::new(device);
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("models"),
            bind_group_layouts: &[Some(&camera_layout), Some(materials.layout())],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("model.wgsl"));
        let looks = [(false, false), (false, true), (true, false), (true, true)];
        let pipelines = looks.map(|(is_see_through, is_double_sided)| {
            let look = Look { is_see_through, is_double_sided };
            (look, create_pipeline(device, &layout, &shader, (format, look)))
        });
        Self { materials, camera_layout, pipelines: pipelines.into(), loaded: BTreeMap::new() }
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
            let parts =
                parts.map(|(mesh, material)| Part::new((device, queue), mesh, material)).collect();
            // Frees the copies of the textures that were made on the way to the graphics card.
            device.poll(wgpu::PollType::wait_indefinitely()).map_err(gpu)?;
            Ok(Loaded { bounds: model.bounds, triangles: model.triangles() as u64, parts })
        };
        let loaded = models.iter().map(|(name, model)| Ok((name.clone(), load(model)?)));
        self.loaded = loaded.collect::<Result<_, RenderError>>()?;
        Ok(())
    }

    /// Refuses a picture that would keep the graphics card busy for too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        let (mut triangles, mut parts) = (0_u64, 0_u64);
        for loaded in frame.models.iter().filter_map(|it| self.loaded.get(&it.model)) {
            triangles = triangles.saturating_add(loaded.triangles);
            parts = parts.saturating_add(loaded.parts.len() as u64);
        }
        let is_too_much = triangles > MAX_PICTURE_TRIANGLES || parts > MAX_PICTURE_PARTS;
        if is_too_much { Err(RenderError::TooMuch) } else { Ok(()) }
    }

    /// Everything drawn as a shape: also the models that are not loaded, to make the mistake visible.
    pub(crate) fn items_of(&self, frame: &Frame) -> Vec<Item> {
        let missing = frame.models.iter().filter(|it| !self.loaded.contains_key(&it.model));
        frame.items.iter().copied().chain(missing.map(|it| it.item)).collect()
    }

    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        frame: &Frame,
        camera: &wgpu::Buffer,
    ) -> Prepared<'_> {
        let mut by_model: BTreeMap<&str, Vec<&PlacedModel>> = BTreeMap::new();
        for placed in &frame.models {
            by_model.entry(&placed.model).or_default().push(placed);
        }
        let mut bytes = Vec::new();
        let (mut solid, mut see_through) = (Vec::new(), Vec::new());
        let mut next = 0_u32;
        for (name, places) in by_model {
            let Some(loaded) = self.loaded.get(name) else { continue };
            let first = next;
            for placed in places {
                bytes.extend(place_bytes(placed, loaded.bounds));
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
        let camera = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &self.camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera.as_entire_binding() }],
        });
        let see_through = see_through.into_iter().map(|(_, loaded, place)| (loaded, place));
        Prepared { camera, places, solid, see_through: see_through.collect() }
    }

    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, prepared: &Prepared<'_>) {
        if prepared.solid.is_empty() {
            return;
        }
        pass.set_bind_group(0, &prepared.camera, &[]);
        pass.set_vertex_buffer(1, prepared.places.slice(..));
        for (list, is_see_through) in [(&prepared.solid, false), (&prepared.see_through, true)] {
            for (loaded, places) in list {
                let parts = loaded.parts.iter();
                for part in parts.filter(|part| part.look.is_see_through == is_see_through) {
                    let Some(pipeline) = self.pipelines.get(&part.look) else { continue };
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(1, &part.material, &[]);
                    pass.set_vertex_buffer(0, part.vertices.slice(..));
                    pass.set_index_buffer(part.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..part.count, 0, places.clone());
                }
            }
        }
    }
}

impl Part {
    fn new(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        mesh: &Mesh,
        material: wgpu::BindGroup,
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
        let look = Look {
            is_see_through: mesh.material.alpha == Alpha::Blend,
            is_double_sided: mesh.material.double_sided,
        };
        Self {
            look,
            material,
            vertices: buffer(&vertices, wgpu::BufferUsages::VERTEX),
            indices: buffer(&indices, wgpu::BufferUsages::INDEX),
            count: u32::try_from(mesh.indices.len()).unwrap_or(u32::MAX),
        }
    }
}

/// The three rows that move a point of the model to its place, and the colour that multiplies it.
fn place_bytes(placed: &PlacedModel, [low, high]: [Vec3; 2]) -> Vec<u8> {
    let extent = high - low;
    let room = Vec3::from(placed.item.size);
    // A flat model has no thickness to fit.
    let fits = room.to_array().into_iter().zip(extent.to_array());
    let fits = fits.filter(|(_, extent)| *extent > 0.0).map(|(room, extent)| room / extent);
    let scale = fits.fold(f32::INFINITY, f32::min);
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

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    (format, look): (wgpu::TextureFormat, Look),
) -> wgpu::RenderPipeline {
    let vertex =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm16x4];
    let place =
        wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4];
    let buffer = |array_stride, step_mode, attributes| {
        Some(wgpu::VertexBufferLayout { array_stride, step_mode, attributes })
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("models"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[
                buffer(BYTES_PER_VERTEX, wgpu::VertexStepMode::Vertex, &vertex),
                buffer(BYTES_PER_PLACE, wgpu::VertexStepMode::Instance, &place),
            ],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: (!look.is_double_sided).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(!look.is_see_through),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: None,
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: look.is_see_through.then_some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
