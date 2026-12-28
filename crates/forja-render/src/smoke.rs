use std::cell::OnceCell;

use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::frame::{PlacedHole, PlacedSmoke, eye_of, to_bytes};
use crate::painter::LIGHT;
use crate::view::{Stage, Views};
use crate::{Frame, MAX_PICTURE_HOLES};

/// Corners of a box drawn as one strip.
const VERTICES: u32 = 14;
/// Places of the amounts for each cell of the light, along each axis.
const COARSER: u32 = 2;
/// Cells of a side of the groups that `smoke_light.wgsl` computes together.
const GROUP: u32 = 4;
/// Most places along an axis, which is also the limit of a graphics card.
const MAX_PLACES: u32 = 2048;
/// Exponent of e at which almost nothing is seen, as in the fog.
const NEARLY_HIDDEN: f32 = 3.0;
/// Places of a side of the noise.
const NOISE_SIDE: u32 = 32;

/// Draws the smoke that fills rooms.
#[derive(Default)]
pub(crate) struct SmokePainter(OnceCell<Tools>);

/// Made when a scene first has smoke, because it takes a while.
struct Tools {
    light: wgpu::ComputePipeline,
    picture: wgpu::RenderPipeline,
    noise: wgpu::TextureView,
    repeating: wgpu::Sampler,
}

/// The smoke of one picture, from far to near.
pub(crate) struct Prepared(Vec<Cloud>);

struct Cloud {
    numbers: wgpu::Buffer,
    amounts: wgpu::TextureView,
    lights: wgpu::TextureView,
    /// Cells of the light.
    size: [u32; 3],
}

impl Prepared {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl SmokePainter {
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
    ) -> Prepared {
        let eye = Vec3::from(frame.camera.position);
        let mut smokes: Vec<(f32, &PlacedSmoke)> = seen_in(frame)
            .map(|smoke| {
                let (low, high) = smoke.ends();
                ((low + high).distance_squared(eye * 2.0), smoke)
            })
            .collect();
        smokes.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        let seconds = (frame.tick as f64 * f64::from(frame.tick_seconds)) as f32;
        let clouds = smokes.into_iter().map(|(_, smoke)| {
            let numbers = numbers_of(smoke, &frame.smoke_holes, seconds);
            let size = smoke.size.map(|places| places.div_ceil(COARSER));
            Cloud {
                numbers: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("smoke"),
                    contents: &to_bytes(&numbers),
                    usage: wgpu::BufferUsages::UNIFORM,
                }),
                amounts: create_grid(device, queue, smoke.size, &smoke.amounts),
                lights: create_lights(device, size),
                size,
            }
        });
        Prepared(clouds.collect())
    }

    /// Computes the light in all the smoke. `view` has the shadows.
    pub(crate) fn light(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        (views, view): (&Views, &wgpu::BindGroup),
        prepared: &Prepared,
    ) {
        if prepared.is_empty() {
            return;
        }
        let tools = self.0.get_or_init(|| Tools::new(device, queue, views));
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&tools.light);
        pass.set_bind_group(0, view, &[]);
        for cloud in &prepared.0 {
            let resources = [
                cloud.numbers.as_entire_binding(),
                wgpu::BindingResource::TextureView(&cloud.amounts),
                wgpu::BindingResource::TextureView(&cloud.lights),
            ];
            let layout = tools.light.get_bind_group_layout(1);
            pass.set_bind_group(1, &bind(device, &layout, resources), &[]);
            let [width, height, depth] = cloud.size.map(|cells| cells.div_ceil(GROUP));
            pass.dispatch_workgroups(width, height, depth);
        }
    }

    /// Draws all of it, once it has its light. The first group of bindings is already there. `depth`
    /// is that of the pass, which does not write it.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        prepared: &Prepared,
        depth: &wgpu::TextureView,
    ) {
        let Some(tools) = self.0.get().filter(|_| !prepared.is_empty()) else { return };
        pass.set_pipeline(&tools.picture);
        for cloud in &prepared.0 {
            let resources = [
                cloud.numbers.as_entire_binding(),
                wgpu::BindingResource::TextureView(&cloud.amounts),
                wgpu::BindingResource::TextureView(&cloud.lights),
                wgpu::BindingResource::TextureView(&tools.noise),
                wgpu::BindingResource::Sampler(&tools.repeating),
                wgpu::BindingResource::TextureView(depth),
            ];
            let layout = tools.picture.get_bind_group_layout(1);
            pass.set_bind_group(1, &bind(device, &layout, resources), &[]);
            pass.draw(0..VERTICES, 0..1);
        }
    }
}

impl PlacedSmoke {
    /// Its lowest and its highest corner.
    fn ends(&self) -> (Vec3, Vec3) {
        let low = Vec3::from(self.corner);
        (low, low + Vec3::from_array(self.size.map(|places| places as f32)) * self.side)
    }

    /// Whether it can be drawn: its numbers fit together, and something of it is left.
    fn is_seen(&self) -> bool {
        let places = self.size.iter().try_fold(1_usize, |all, it| all.checked_mul(*it as usize));
        let has_places = self.size.iter().all(|it| (1..=MAX_PLACES).contains(it));
        has_places && places == Some(self.amounts.len()) && self.strength > 0.0
    }
}

fn seen_in(frame: &Frame) -> impl Iterator<Item = &PlacedSmoke> {
    frame.smokes.iter().filter(|smoke| smoke.is_seen())
}

/// Whether some smoke may be between the camera and a point. What has none before it is drawn after
/// the smoke, and the rest before.
pub(crate) fn may_hide(frame: &Frame, point: Vec3) -> bool {
    let [x, y, z, is_place] = eye_of(&frame.camera);
    let eye = Vec3::new(x, y, z);
    // Without perspective it is a direction.
    let way = if is_place > 0.0 { eye - point } else { eye * forja_schema::FAR_METRES };
    seen_in(frame).any(|smoke| {
        let (low, high) = smoke.ends();
        let (one, other) = ((low - point) / way, (high - point) / way);
        let start = one.min(other).max_element().max(0.0);
        let end = one.max(other).min_element().min(1.0);
        start <= end
    })
}

/// The shader's `Smoke`.
fn numbers_of(smoke: &PlacedSmoke, holes: &[PlacedHole], seconds: f32) -> Vec<f32> {
    let (low, high) = smoke.ends();
    // The newest ones.
    let holes = holes.iter().rev().take(MAX_PICTURE_HOLES);
    let count = holes.len() as f32;
    let mut numbers = low.extend(smoke.side).to_array().to_vec();
    numbers.extend((high - low).extend(count).to_array());
    numbers.extend(Vec3::from(smoke.color).extend(NEARLY_HIDDEN / smoke.visibility).to_array());
    numbers.extend([seconds, smoke.strength, 0.0, 0.0]);
    let empty = std::iter::repeat_n([0.0; 8], MAX_PICTURE_HOLES);
    let holes = holes.map(|PlacedHole { from: [x, y, z], to: [a, b, c], radius }| {
        [*x, *y, *z, *radius, *a, *b, *c, 0.0]
    });
    numbers.extend(holes.chain(empty).take(MAX_PICTURE_HOLES).flatten());
    numbers
}

impl Tools {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, views: &Views) -> Self {
        let common = include_str!("smoke.wgsl");
        let compile =
            |label, source: &str| Stage::compile(device, label, &[common, source].concat());
        let light = compile("light in smoke", include_str!("smoke_light.wgsl"));
        let picture = compile("smoke", include_str!("smoke_picture.wgsl"));
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let grid = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        };
        let written = wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: LIGHT,
            view_dimension: wgpu::TextureViewDimension::D3,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let depths = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let light_layout =
            create_layout(device, views, (wgpu::ShaderStages::COMPUTE, &[numbers, grid, written]));
        let picture_layout = create_layout(
            device,
            views,
            (wgpu::ShaderStages::VERTEX_FRAGMENT, &[numbers, grid, grid, grid, sampler, depths]),
        );
        let light = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("light in smoke"),
            layout: Some(&light_layout),
            module: &light,
            entry_point: None,
            compilation_options: Default::default(),
            cache: None,
        });
        // The shader compares the depth. With it, the smoke in front of a wall would be cut.
        let depth = Stage::Picture.depth(false).map(|it| wgpu::DepthStencilState {
            depth_compare: Some(wgpu::CompareFunction::Always),
            ..it
        });
        let picture = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("smoke"),
            layout: Some(&picture_layout),
            vertex: wgpu::VertexState {
                module: &picture,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                // The far sides of the box, which are seen from inside too.
                cull_mode: Some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: depth,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &picture,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &Stage::Picture
                    .targets(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
            }),
            multiview_mask: None,
            cache: None,
        });
        let repeating = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("smoke"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let noise = create_grid(device, queue, [NOISE_SIDE; 3], &lumps());
        Self { light, picture, noise, repeating }
    }
}

fn create_layout(
    device: &wgpu::Device,
    views: &Views,
    (visibility, types): (wgpu::ShaderStages, &[wgpu::BindingType]),
) -> wgpu::PipelineLayout {
    let entries = (0..).zip(types);
    let entries: Vec<_> = entries
        .map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: *ty,
            count: None,
        })
        .collect();
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("smoke"),
        entries: &entries,
    });
    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("smoke"),
        bind_group_layouts: &[Some(&views.layout), Some(&layout)],
        immediate_size: 0,
    })
}

fn bind<const COUNT: usize>(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: [wgpu::BindingResource<'_>; COUNT],
) -> wgpu::BindGroup {
    let entries = (0..).zip(resources);
    let entries: Vec<_> =
        entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource }).collect();
    let label = Some("smoke");
    device.create_bind_group(&wgpu::BindGroupDescriptor { label, layout, entries: &entries })
}

/// A block of numbers from 0 to 1, each in one byte.
fn create_grid(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: [u32; 3],
    bytes: &[u8],
) -> wgpu::TextureView {
    let format = wgpu::TextureFormat::R8Unorm;
    let descriptor = block(size, format, wgpu::TextureUsages::TEXTURE_BINDING);
    let order = wgpu::util::TextureDataOrder::LayerMajor;
    let texture = device.create_texture_with_data(queue, &descriptor, order, bytes);
    texture.create_view(&Default::default())
}

fn create_lights(device: &wgpu::Device, size: [u32; 3]) -> wgpu::TextureView {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING;
    device.create_texture(&block(size, LIGHT, usage)).create_view(&Default::default())
}

fn block(
    [width, height, depth_or_array_layers]: [u32; 3],
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("smoke"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    }
}

/// Noise like the top of a cloud, from 0 to 1: high in the middle of round lumps of several sizes,
/// and low where they meet. It repeats after each side.
fn lumps() -> Vec<u8> {
    let side = NOISE_SIDE as f32;
    let places = (0..NOISE_SIDE.pow(3)).map(|index| {
        let [x, y, z] = [index, index / NOISE_SIDE, index / (NOISE_SIDE * NOISE_SIDE)];
        let at = Vec3::from_array([x, y, z].map(|it| (it % NOISE_SIDE) as f32 + 0.5)) / side;
        lump(at, 3) * 0.6 + lump(at, 7) * 0.4
    });
    let places: Vec<f32> = places.collect();
    let low = places.iter().copied().fold(f32::INFINITY, f32::min);
    let high = places.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    places.into_iter().map(|it| ((it - low) / (high - low) * 255.0) as u8).collect()
}

/// How near `at` is to the nearest of some points spread at random, one in each of `cells` along
/// each axis.
fn lump(at: Vec3, cells: i32) -> f32 {
    let at = at * cells as f32;
    let own = at.floor();
    let mut nearest = f32::INFINITY;
    for index in 0..27 {
        let by = [index % 3, index / 3 % 3, index / 9].map(|it| it as f32 - 1.0);
        let cell = own + Vec3::from_array(by);
        let [x, y, z] = cell.to_array().map(|it| (it as i32).rem_euclid(cells).unsigned_abs());
        let bits = x.wrapping_mul(1_597_334_673)
            ^ y.wrapping_mul(3_812_015_801)
            ^ z.wrapping_add(cells.unsigned_abs()).wrapping_mul(2_798_796_415);
        let chance = |turn: u32| {
            let mixed = (bits ^ turn).wrapping_mul(1_597_334_673);
            let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(2_798_796_415);
            (mixed >> 8) as f32 / 16_777_216.0
        };
        let point = cell + Vec3::new(chance(11), chance(23), chance(37));
        nearest = nearest.min(point.distance_squared(at));
    }
    1.0 - nearest.sqrt()
}
