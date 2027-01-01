use std::cell::OnceCell;

use forja_schema::{Colors, Look};
use glam::{Mat3, Vec3};
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::painter::{COLOR, LIGHT};
use crate::picture_device::PictureDevice;

/// Most times that the light is halved to spread it.
const MAX_STEPS: u32 = 6;
/// Smallest side of the picture that is halved again.
const SMALLEST_SIDE: u32 = 4;
/// How much of each step comes from the next, wider one.
const WIDER: f64 = 0.6;

/// Turns the light of a scene into a picture.
pub(crate) struct Finish {
    first: wgpu::RenderPipeline,
    shrink: wgpu::RenderPipeline,
    grow: wgpu::RenderPipeline,
    finish: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    zones: Zones,
    /// Made when a picture first needs it, because most have as many pixels as what shows them.
    small: OnceCell<Small>,
    sampler: wgpu::Sampler,
    /// Takes the place of the spread light when there is none.
    nothing: wgpu::TextureView,
}

/// The steps that find how strong light changes in each zone, so that white keeps its detail.
struct Zones {
    find: wgpu::RenderPipeline,
    halve: wgpu::RenderPipeline,
    /// The widest step, those after it and the last one.
    widest: wgpu::RenderPipeline,
    join: wgpu::RenderPipeline,
    last: wgpu::RenderPipeline,
}

/// The last steps of a picture that is drawn small and then enlarged.
struct Small {
    finish: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    enlarge: wgpu::RenderPipeline,
    sharpen: wgpu::RenderPipeline,
    /// The same for a picture that was not enlarged.
    sharpen_light: wgpu::RenderPipeline,
}

/// Pixels to draw of a side of `side` pixels.
pub(crate) fn share_of(side: u32, resolution: f32) -> u32 {
    ((side as f32 * resolution).round() as u32).clamp(1, side.max(1))
}

impl Small {
    fn new(device: &wgpu::Device) -> Self {
        let shader = with_bands(device, "finish", include_str!("finish.wgsl"));
        let enlarge = with_bands(device, "enlarge", include_str!("enlarge.wgsl"));
        let edges = device.create_shader_module(wgpu::include_wgsl!("edges.wgsl"));
        let pipeline = |shader, entry_point, format, constants: &[_]| {
            create_pipeline(device, (shader, entry_point, constants), format, (None, 1))
        };
        Self {
            finish: pipeline(&shader, "finish", LIGHT, &[]),
            edges: pipeline(&edges, "fragment", LIGHT, &[]),
            enlarge: pipeline(&enlarge, "enlarge", LIGHT, &[]),
            sharpen: pipeline(&enlarge, "sharpen", COLOR, &[]),
            sharpen_light: pipeline(&enlarge, "sharpen", COLOR, &[("IS_LIGHT", 1.0)]),
        }
    }
}

fn with_bands(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    let bands = include_str!("bands.wgsl");
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(format!("{bands}{source}").into()),
    })
}

pub(crate) fn create_pipeline(
    device: &wgpu::Device,
    (shader, entry_point, constants): (&wgpu::ShaderModule, &str, &[(&str, f64)]),
    format: wgpu::TextureFormat,
    (blend, samples): (Option<wgpu::BlendState>, u32),
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry_point),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry_point),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants,
                ..Default::default()
            },
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Finish {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = with_bands(device, "finish", include_str!("finish.wgsl"));
        let edges = device.create_shader_module(wgpu::include_wgsl!("edges.wgsl"));
        let pipeline = |shader, entry_point, format, constants: &[_], blend| {
            create_pipeline(device, (shader, entry_point, constants), format, (blend, 1))
        };
        let component = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Constant,
            dst_factor: wgpu::BlendFactor::OneMinusConstant,
            operation: wgpu::BlendOperation::Add,
        };
        let mix = wgpu::BlendState { color: component, alpha: component };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            first: pipeline(&shader, "shrink", LIGHT, &[("IS_FIRST", 1.0)], None),
            shrink: pipeline(&shader, "shrink", LIGHT, &[], None),
            grow: pipeline(&shader, "grow", LIGHT, &[], Some(mix)),
            finish: pipeline(&shader, "finish", COLOR, &[], None),
            edges: pipeline(&edges, "fragment", COLOR, &[], None),
            zones: Zones {
                find: pipeline(&shader, "find_zones", LIGHT, &[], None),
                halve: pipeline(&shader, "halve_zones", LIGHT, &[], None),
                widest: pipeline(&shader, "join_zones", LIGHT, &[("IS_WIDEST", 1.0)], None),
                join: pipeline(&shader, "join_zones", LIGHT, &[], None),
                last: pipeline(&shader, "join_zones", LIGHT, &[("IS_LAST", 1.0)], None),
            },
            small: OnceCell::new(),
            sampler,
            nothing: create_step(device, LIGHT, (1, 1)),
        }
    }

    /// Writes `light`, of `size`, in `picture`, and enlarges it if it is smaller. Without a look, the
    /// light as it is. `exposure` is a pixel that multiplies the one of the look. With `keeps_pixels`
    /// edges are never smoothed and colours are never mixed. One that `is_steady` has smooth edges
    /// already.
    pub(crate) fn apply(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (look, exposure, eye): (Option<&Look>, Option<&wgpu::Texture>, Mat3),
        (light, size, picture): (&wgpu::TextureView, (u32, u32), &wgpu::Texture),
        (keeps_pixels, is_steady): (bool, bool),
    ) {
        let full = (picture.width(), picture.height());
        let spread = look.filter(|look| look.glow > 0.0);
        let spread = spread.and_then(|_| self.spread(device, encoder, light, size));
        // A picture that is enlarged hides them after that.
        let hides_bands = if keeps_pixels || size != full || is_steady { 0.0 } else { 1.0 };
        // Pixel art is made of the exact colours that somebody chose.
        let usual = if keeps_pixels { Colors::Vivid } else { Colors::Natural };
        let is_natural = look.is_some_and(|look| look.colors.unwrap_or(usual) == Colors::Natural);
        let numbers = look.map_or([[0.0; 4]; 5], |look| {
            let tint = Vec3::from(look.tint) * look.exposure;
            let [red, green, blue] = [eye.x_axis, eye.y_axis, eye.z_axis]
                .map(|column| (column * tint).extend(0.0).to_array());
            [
                [1.0, look.glow, 1.0, look.contrast],
                [look.saturation, hides_bands, f32::from(is_natural), 0.0],
                red,
                green,
                blue,
            ]
        });
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("look"),
            contents: &to_bytes(numbers.as_flattened()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        if let Some(exposure) = exposure {
            let numbers =
                wgpu::TexelCopyBufferInfo { buffer: &numbers, layout: Default::default() };
            encoder.copy_texture_to_buffer(exposure.as_image_copy(), numbers, exposure.size());
        }
        let glow = spread.as_ref().unwrap_or(&self.nothing);
        let mut entries = vec![
            (0, wgpu::BindingResource::TextureView(light)),
            (1, wgpu::BindingResource::Sampler(&self.sampler)),
            (2, wgpu::BindingResource::TextureView(glow)),
            (3, numbers.as_entire_binding()),
        ];
        let zones = is_natural.then(|| self.find_zones(device, encoder, &entries, size)).flatten();
        let zones = zones.as_ref().unwrap_or(&self.nothing);
        entries.push((4, wgpu::BindingResource::TextureView(zones)));
        let target = picture.create_view(&Default::default());
        let is_smooth = !keeps_pixels && look.is_some_and(|look| look.smooth_edges);
        let small_steps = || self.small.get_or_init(|| Small::new(device));
        if is_steady {
            let steps = small_steps();
            let soft = device.take_step(LIGHT, full);
            fill(device, encoder, &steps.finish, &entries, (&soft, 0.0));
            let source = [(0, wgpu::BindingResource::TextureView(&soft))];
            return fill(device, encoder, &steps.sharpen_light, &source, (&target, 0.0));
        }
        if size != full {
            let steps = small_steps();
            let mut small = device.take_step(LIGHT, size);
            fill(device, encoder, &steps.finish, &entries, (&small, 0.0));
            if is_smooth {
                let smooth = device.take_step(LIGHT, size);
                fill(device, encoder, &steps.edges, &self.source(&small), (&smooth, 0.0));
                small = smooth;
            }
            let large = device.take_step(LIGHT, full);
            for (pipeline, source, target) in
                [(&steps.enlarge, &small, &large), (&steps.sharpen, &large, &target)]
            {
                let source = [(0, wgpu::BindingResource::TextureView(source))];
                fill(device, encoder, pipeline, &source, (target, 0.0));
            }
            return;
        }
        if !is_smooth {
            return fill(device, encoder, &self.finish, &entries, (&target, 0.0));
        }
        let stepped = device.take_step(COLOR, size);
        fill(device, encoder, &self.finish, &entries, (&stepped, 0.0));
        fill(device, encoder, &self.edges, &self.source(&stepped), (&target, 0.0));
    }

    /// What strong light changes in each zone, at an eighth of the size. Nothing when the picture is
    /// too small.
    fn find_zones(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        entries: &[(u32, wgpu::BindingResource<'_>)],
        (width, height): (u32, u32),
    ) -> Option<wgpu::TextureView> {
        let (mut width, mut height) = (width / 8, height / 8);
        // At least three steps: the widest, one that joins and the last.
        if width.min(height) < 4 * SMALLEST_SIDE {
            return None;
        }
        let first = device.take_step(LIGHT, (width, height));
        fill(device, encoder, &self.zones.find, entries, (&first, 0.0));
        let mut sizes = vec![(width, height)];
        let mut steps = vec![first];
        while width.min(height) >= 2 * SMALLEST_SIDE {
            (width, height) = (width / 2, height / 2);
            let half = device.take_step(LIGHT, (width, height));
            fill(device, encoder, &self.zones.halve, &self.source(steps.last()?), (&half, 0.0));
            steps.push(half);
            sizes.push((width, height));
        }
        let mut joined: Option<wgpu::TextureView> = None;
        for index in (0..steps.len().saturating_sub(1)).rev() {
            let next = device.take_step(LIGHT, *sizes.get(index)?);
            let mut entries = self.source(steps.get(index)?).to_vec();
            entries
                .push((2, wgpu::BindingResource::TextureView(steps.get(index.saturating_add(1))?)));
            let pipeline = match (&joined, index) {
                (None, _) => &self.zones.widest,
                (Some(_), 0) => &self.zones.last,
                (Some(_), _) => &self.zones.join,
            };
            let wider = joined.as_ref().unwrap_or(&self.nothing);
            entries.push((4, wgpu::BindingResource::TextureView(wider)));
            fill(device, encoder, pipeline, &entries, (&next, 0.0));
            joined = Some(next);
        }
        joined
    }

    /// The light around everything, at half the size. Nothing when the picture is too small.
    fn spread(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        light: &wgpu::TextureView,
        (mut width, mut height): (u32, u32),
    ) -> Option<wgpu::TextureView> {
        let mut steps: Vec<wgpu::TextureView> = Vec::new();
        for _ in 0..MAX_STEPS {
            if width.min(height) < SMALLEST_SIDE {
                break;
            }
            (width, height) = (width / 2, height / 2);
            let half = device.take_step(LIGHT, (width, height));
            let pipeline = if steps.is_empty() { &self.first } else { &self.shrink };
            let source = self.source(steps.last().unwrap_or(light));
            fill(device, encoder, pipeline, &source, (&half, 0.0));
            steps.push(half);
        }
        let mut wider = steps.pop()?;
        while let Some(step) = steps.pop() {
            fill(device, encoder, &self.grow, &self.source(&wider), (&step, WIDER));
            wider = step;
        }
        Some(wider)
    }

    /// What a step reads.
    fn source<'a>(&'a self, view: &'a wgpu::TextureView) -> [(u32, wgpu::BindingResource<'a>); 2] {
        [
            (0, wgpu::BindingResource::TextureView(view)),
            (1, wgpu::BindingResource::Sampler(&self.sampler)),
        ]
    }
}

/// Draws over the whole `target`; `share` is how much of what `pipeline` mixes is new.
pub(crate) fn fill(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    entries: &[(u32, wgpu::BindingResource<'_>)],
    (target, share): (&wgpu::TextureView, f64),
) {
    let entries: Vec<_> = entries
        .iter()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: *binding,
            resource: resource.clone(),
        })
        .collect();
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("finish"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &entries,
    });
    let load =
        if share > 0.0 { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(wgpu::Color::BLACK) };
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("finish"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.set_blend_constant(wgpu::Color { r: share, g: share, b: share, a: share });
    pass.draw(0..3, 0..1);
}

pub(crate) fn create_step(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glow"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
