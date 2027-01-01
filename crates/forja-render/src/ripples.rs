use glam::{Mat4, Vec2, Vec3};
use wgpu::util::DeviceExt;

use crate::PlacedRipple;
use crate::frame::to_bytes;

/// Pixels of a side of the map.
const SIDE: u32 = 512;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Ripples further than this from the camera are not seen, in metres.
const FAR: f32 = 60.0;
/// The largest side of a map and the smallest, in metres.
const SIDES: [f32; 2] = [8.0, 64.0];
/// How far a ring gets from its middle, in metres, besides twice the radius of what made it.
const SPREAD: f32 = 4.0;
/// How far over or under the surface of the water a ripple may be to be of it, in metres.
const NEAR: f32 = 0.5;

/// Draws the ripples of some water on a map of its height.
pub(crate) struct RippleMaps {
    pipeline: wgpu::RenderPipeline,
    /// For water that nothing moves.
    still: wgpu::TextureView,
}

/// A map, its lowest corner along x and z and its side in metres.
pub(crate) struct RippleMap {
    pub(crate) view: wgpu::TextureView,
    /// The last number is 1 when there are ripples.
    pub(crate) place: [f32; 4],
}

impl RippleMaps {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = crate::log_made::module(device, wgpu::ShaderModuleDescriptor {
            label: Some("ripples"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ripples.wgsl").into()),
        });
        let ring = wgpu::VertexBufferLayout {
            array_stride: 20,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x3],
        };
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
            label: Some("ripples"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(ring)],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: FORMAT,
                    blend: Some(wgpu::BlendState { color: add, alpha: add }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, still: create_map(device, 1) }
    }

    /// The map of the `ripples` that are on some water. `from_scene` goes to its box, whose sides are
    /// at -1 and 1 and whose half is `half`, and `eye` is where the camera is.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        ripples: &[PlacedRipple],
        (from_scene, half, eye): (Mat4, Vec3, Vec3),
    ) -> RippleMap {
        let is_here = |it: &&PlacedRipple| {
            let place = Vec3::from(it.position);
            let inner = from_scene.transform_point3(place);
            let height = (inner.y - 1.0) * half.y;
            let is_in = inner.x.abs() <= 1.0 && inner.z.abs() <= 1.0 && height.abs() <= NEAR;
            is_in && place.distance(eye) <= FAR
        };
        let here: Vec<&PlacedRipple> = ripples.iter().filter(is_here).collect();
        let [low, high] = here.iter().fold([Vec2::MAX, Vec2::MIN], |[low, high], it| {
            let ([x, _, z], reach) = (it.position, it.radius * 2.0 + SPREAD);
            let place = Vec2::new(x, z);
            [low.min(place - reach), high.max(place + reach)]
        });
        if here.is_empty() {
            return RippleMap { view: self.still.clone(), place: [0.0, 0.0, 1.0, 0.0] };
        }
        // Few sides, and whole pixels, so that the rings do not shake when the map moves.
        let [least, most] = SIDES;
        let mut side = least;
        while side < (high - low).max_element() && side < most {
            side *= 2.0;
        }
        let pixel = side / SIDE as f32;
        let half = Vec2::splat(side / 2.0);
        // When not all of them fit, those near the camera do.
        let middle = Vec2::new(eye.x, eye.z)
            .clamp((low + half).min((low + high) / 2.0), (high - half).max((low + high) / 2.0));
        let corner = ((middle - half) / pixel).round() * pixel;
        let place = [corner.x, corner.y, side, 1.0];
        let buffer = |contents: &[f32], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ripples"),
                contents: &to_bytes(contents),
                usage,
            })
        };
        let rings: Vec<f32> = here
            .iter()
            .flat_map(|it| [it.position[0], it.position[2], it.radius, it.height, it.age])
            .collect();
        let rings = buffer(&rings, wgpu::BufferUsages::VERTEX);
        let numbers = buffer(&place, wgpu::BufferUsages::UNIFORM);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ripples"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: numbers.as_entire_binding() }],
        });
        let view = create_map(device, SIDE);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ripples"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.set_vertex_buffer(0, rings.slice(..));
        pass.draw(0..4, 0..u32::try_from(here.len()).unwrap_or(u32::MAX));
        drop(pass);
        RippleMap { view, place }
    }
}

fn create_map(device: &wgpu::Device, side: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("ripples"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
