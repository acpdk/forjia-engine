use std::f32::consts::TAU;

use forja_schema::Water;
use glam::{Mat4, Quat, Vec2, Vec3};
use wgpu::util::DeviceExt;

use crate::device::Device;
use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::ripples::{RippleMap, RippleMaps};
use crate::view::{Stage, Views};
use crate::{Frame, Item, PlacedWater};

/// Cells along each side of the surface.
const CELLS: u16 = 128;
/// Waves of different lengths that are added.
const WAVES: usize = 32;
/// How many times longer than high the largest waves are.
const LENGTH: f32 = 22.0;
/// The longest wave of still water and the shortest of any, in metres.
const LEAST_LENGTH: f32 = 0.6;
const SHORTEST: f32 = 0.05;
/// What makes water fall, in metres per second each second.
const GRAVITY: f64 = 9.81;
/// Share of the light that is lost along a way as long as the `clarity`, as an exponent.
const LOST: f32 = 2.0;

/// Draws water over a picture that has everything else.
pub(crate) struct WaterPainter {
    surface: wgpu::RenderPipeline,
    inside: wgpu::RenderPipeline,
    sides: wgpu::RenderPipeline,
    sources: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    ripples: RippleMaps,
    corners: wgpu::Buffer,
    order: wgpu::Buffer,
}

/// One wave: its turns along x and z in radians for each metre, how high it is, and where in its
/// turn it is.
type Wave = [f32; 4];

impl WaterPainter {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let source = concat!(
            include_str!("picture_rays.wgsl"),
            include_str!("noise.wgsl"),
            include_str!("behind.wgsl"),
            include_str!("stirred.wgsl"),
            include_str!("water.wgsl")
        );
        let shader = Stage::compile(device, "water", source);
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let texture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let entries = [
            numbers,
            texture(wgpu::TextureSampleType::Depth),
            texture(wgpu::TextureSampleType::Float { filterable: true }),
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            numbers,
            texture(wgpu::TextureSampleType::Float { filterable: true }),
        ];
        let entries: Vec<_> = (0..)
            .zip(entries)
            .map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty,
                count: None,
            })
            .collect();
        let sources = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water"),
            bind_group_layouts: &[Some(&views.layout), Some(&sources)],
            immediate_size: 0,
        });
        let pipeline = |[vertex, fragment]: [&str; 2], buffers: &[_], cull_mode, depth_stencil| {
            crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
                label: Some("water"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                depth_stencil,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &[Some(LIGHT.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let corner = wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2],
        };
        let buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("water"),
                contents,
                usage,
            })
        };
        let (corners, order) = grid();
        Self {
            surface: pipeline(
                ["vertex", "fragment"],
                &[Some(corner)],
                None,
                Stage::Picture.depth(true),
            ),
            inside: pipeline(["vertex_inside", "fragment_inside"], &[], None, None),
            sides: pipeline(
                ["vertex_side", "fragment_inside"],
                &[],
                Some(wgpu::Face::Back),
                Stage::Picture.depth(false),
            ),
            sources,
            ripples: RippleMaps::new(device),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("water"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            corners: buffer(&to_bytes(&corners), wgpu::BufferUsages::VERTEX),
            order: buffer(
                &order.iter().flat_map(|it| it.to_le_bytes()).collect::<Vec<u8>>(),
                wgpu::BufferUsages::INDEX,
            ),
        }
    }

    /// Draws the water of `frame` in `light`, whose things are in `depth`. Returns the depth with
    /// the water too. The camera is in `view` and at `eye`, and `matrix` goes from the scene to the
    /// picture.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (view, matrix, eye): (&wgpu::BindGroup, Mat4, Vec3),
        frame: &Frame,
        (light, depth): (&wgpu::TextureView, &wgpu::TextureView),
    ) -> wgpu::TextureView {
        // In 64 bits, because far things are only told apart by the last digits.
        let to_scene = matrix.as_dmat4().inverse().as_mat4().to_cols_array();
        let to_scene = uniform(device, &to_scene);
        let seconds = frame.tick as f64 * f64::from(frame.tick_seconds);
        let mut waters: Vec<_> = frame
            .waters
            .iter()
            .map(|water| {
                let place = Place::from(&water.item);
                let on_it = (place.from_scene, place.half, eye);
                let ripples = self.ripples.draw(device, encoder, &frame.ripples, on_it);
                Prepared::new(device, (water, place, ripples), seconds, eye)
            })
            .collect();
        // What is behind is seen through what is in front.
        waters.sort_by(|a, b| b.away.total_cmp(&a.away));
        // Neither the picture nor its depth can be read while they are drawn.
        let before = create_like(device, light);
        let depth_before = create_like(device, depth);
        let with_water = create_like(device, depth);
        copy(encoder, depth, &with_water);
        for water in &waters {
            let entries = [
                to_scene.as_entire_binding(),
                wgpu::BindingResource::TextureView(&depth_before),
                wgpu::BindingResource::TextureView(&before),
                wgpu::BindingResource::Sampler(&self.sampler),
                water.numbers.as_entire_binding(),
                wgpu::BindingResource::TextureView(&water.ripples.view),
            ];
            let entries: Vec<_> = (0..)
                .zip(entries)
                .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
                .collect();
            let sources = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("water"),
                layout: &self.sources,
                entries: &entries,
            });
            copy(encoder, light, &before);
            copy(encoder, &with_water, &depth_before);
            let mut pass = begin(encoder, light, Some(&with_water));
            pass.set_pipeline(&self.surface);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &sources, &[]);
            pass.set_vertex_buffer(0, self.corners.slice(..));
            pass.set_index_buffer(self.order.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..u32::try_from(self.order.size()).unwrap_or(0) / 2, 0, 0..1);
            drop(pass);
            if water.eye == Eye::Above {
                continue;
            }
            copy(encoder, light, &before);
            copy(encoder, &with_water, &depth_before);
            let is_inside = water.eye == Eye::Inside;
            let mut pass = begin(encoder, light, (!is_inside).then_some(&with_water));
            pass.set_pipeline(if is_inside { &self.inside } else { &self.sides });
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &sources, &[]);
            pass.draw(0..if is_inside { 3 } else { 24 }, 0..1);
        }
        with_water
    }
}

/// The box of some water.
struct Place {
    half: Vec3,
    /// From its box, whose sides are at -1 and 1.
    to_scene: Mat4,
    from_scene: Mat4,
}

impl From<&Item> for Place {
    fn from(item: &Item) -> Self {
        let half = Vec3::from(item.size).max(Vec3::splat(0.001)) / 2.0;
        let turn = Quat::from_array(item.rotation);
        let to_scene = Mat4::from_scale_rotation_translation(half, turn, item.position.into());
        Self { half, to_scene, from_scene: to_scene.inverse() }
    }
}

/// The water of an entity, ready to draw.
struct Prepared {
    ripples: RippleMap,
    numbers: wgpu::Buffer,
    /// How far from the camera it is.
    away: f32,
    eye: Eye,
}

/// Where the camera is.
#[derive(Clone, Copy, PartialEq)]
enum Eye {
    Inside,
    /// Over it, where its sides are not seen.
    Above,
    Beside,
}

impl Prepared {
    fn new(
        device: &wgpu::Device,
        (placed, place, ripples): (&PlacedWater, Place, RippleMap),
        seconds: f64,
        eye: Vec3,
    ) -> Self {
        let PlacedWater { water, item } = placed;
        let Place { half, to_scene, from_scene } = place;
        let waves = waves_of(water, seconds);
        let within = from_scene.transform_point3(eye);
        let top = to_scene.transform_point3(within.with_y(1.0)).y + height_at(&waves, eye);
        let is_around = within.x.abs().max(within.z.abs()) < 1.0;
        let eye = match is_around {
            true if within.y > -1.0 && eye.y < top => Eye::Inside,
            true => Eye::Above,
            false => Eye::Beside,
        };
        let near = (within * half).clamp(-half, half);
        let away = (within * half).distance(near);
        let reach = (near.x.abs() + half.x).max(near.z.abs() + half.z);
        let [x, z] = water.flow.map(|it| (f64::from(it) * seconds % 1000.0) as f32);
        let color = Vec3::from(item.color).extend(water.foam);
        let numbers: Vec<f32> = to_scene
            .to_cols_array()
            .into_iter()
            .chain(from_scene.to_cols_array())
            .chain(half.extend(LOST / water.clarity).to_array())
            .chain(color.to_array())
            .chain([near.x, near.z, reach, water.waves])
            .chain([x, z, (seconds % 3600.0) as f32, 0.0])
            .chain(ripples.place)
            .chain(waves.into_iter().flatten())
            .collect();
        Self { numbers: uniform(device, &numbers), away, eye, ripples }
    }
}

/// The waves of a wind that goes one way: the long ones are higher and go along it, and the short
/// ones go to more sides.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn waves_of(water: &Water, seconds: f64) -> [Wave; WAVES] {
    let longest = (water.waves * LENGTH).max(LEAST_LENGTH);
    let ratio = (SHORTEST / longest).powf(1.0 / (WAVES - 1) as f32);
    let ahead = Vec2::from(water.direction).normalize_or(Vec2::X);
    let mut waves = [[0.0; 4]; WAVES];
    let mut length = longest;
    let mut squares = 0.0;
    for (index, wave) in waves.iter_mut().enumerate() {
        // Two sequences that never repeat and are spread evenly.
        let [side, start] = [0.618_034, 0.754_877_7].map(|it| (it * (index as f32 + 1.0)).fract());
        let part = index as f32 / WAVES as f32;
        let widest = 0.6 + 0.8 * part;
        let way = Vec2::from_angle((side * 2.0 - 1.0) * widest).rotate(ahead);
        let turns = way * TAU / length;
        // Long waves are faster. In 64 bits, or they would shake after some hours.
        let speed = (GRAVITY * f64::from(turns.length())).sqrt();
        let flow = Vec2::from(water.flow).as_dvec2().dot(turns.as_dvec2());
        let turned = (f64::from(start * TAU) - (speed + flow) * seconds) % f64::from(TAU);
        *wave = [turns.x, turns.y, length, turned as f32];
        squares += length * length / 2.0;
        length *= ratio;
    }
    // The height of the large waves is four times how much the water moves from its middle.
    let share = water.waves / (4.0 * squares.sqrt());
    for [_, _, height, _] in &mut waves {
        *height *= share;
    }
    waves
}

/// How high the water is over its rest at a place, near enough to know which side of it the camera
/// is on.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn height_at(waves: &[Wave; WAVES], place: Vec3) -> f32 {
    waves
        .iter()
        .map(|[x, z, height, turned]| height * (x * place.x + z * place.z + turned).cos())
        .sum()
}

/// The corners of a flat grid from -1 to 1, and the order that joins them in triangles.
fn grid() -> (Vec<f32>, Vec<u16>) {
    let along = |at: u16| f32::from(at) / f32::from(CELLS) * 2.0 - 1.0;
    let corners = (0..=CELLS).flat_map(|z| (0..=CELLS).flat_map(move |x| [along(x), along(z)]));
    let row = CELLS.saturating_add(1);
    let order = (0..CELLS).flat_map(|z| {
        (0..CELLS).flat_map(move |x| {
            let first = z.saturating_mul(row).saturating_add(x);
            let below = first.saturating_add(row);
            [
                first,
                below,
                first.saturating_add(1),
                first.saturating_add(1),
                below,
                below.saturating_add(1),
            ]
        })
    });
    (corners.collect(), order.collect())
}

pub(crate) fn uniform(device: &wgpu::Device, numbers: &[f32]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("water"),
        contents: &to_bytes(numbers),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

/// A texture that another one can be copied to.
pub(crate) fn create_like(device: &wgpu::Device, other: &wgpu::TextureView) -> wgpu::TextureView {
    let other = other.texture();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("water"),
        size: other.size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: other.dimension(),
        format: other.format(),
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}

pub(crate) fn copy(
    encoder: &mut wgpu::CommandEncoder,
    from: &wgpu::TextureView,
    to: &wgpu::TextureView,
) {
    let size = from.texture().size();
    encoder.copy_texture_to_texture(
        from.texture().as_image_copy(),
        to.texture().as_image_copy(),
        size,
    );
}

pub(crate) fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    light: &wgpu::TextureView,
    depth: Option<&wgpu::TextureView>,
) -> wgpu::RenderPass<'a> {
    let depth = depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
        stencil_ops: None,
    });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("water"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: light,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: depth,
        ..Default::default()
    })
}
