use std::cell::OnceCell;

use forja_schema::Look;
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::painter::{COLOR, LIGHT};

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
    /// Made when a picture first needs it, because most have as many pixels as what shows them.
    small: OnceCell<Small>,
    sampler: wgpu::Sampler,
    /// Takes the place of the spread light when there is none.
    nothing: wgpu::TextureView,
}

/// The last steps of a picture that is drawn small and then enlarged.
struct Small {
    finish: wgpu::RenderPipeline,
    edges: wgpu::RenderPipeline,
    enlarge: wgpu::RenderPipeline,
    sharpen: wgpu::RenderPipeline,
    join: wgpu::RenderPipeline,
    gather: wgpu::RenderPipeline,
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
            create_pipeline(device, (shader, entry_point, constants), format, None)
        };
        Self {
            finish: pipeline(&shader, "finish", LIGHT, &[]),
            edges: pipeline(&edges, "fragment", LIGHT, &[]),
            gather: pipeline(&shader, "gather", LIGHT, &[]),
            join: create_pipeline(
                device,
                (&shader, "join", &[]),
                COLOR,
                Some(wgpu::BlendState::ALPHA_BLENDING),
            ),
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

fn create_pipeline(
    device: &wgpu::Device,
    (shader, entry_point, constants): (&wgpu::ShaderModule, &str, &[(&str, f64)]),
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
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
        multisample: Default::default(),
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
            create_pipeline(device, (shader, entry_point, constants), format, blend)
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
            small: OnceCell::new(),
            sampler,
            nothing: create_step(device, LIGHT, (1, 1)),
        }
    }

    /// Writes `light`, of `size`, in `picture`, and enlarges it if it is smaller. Without a look, the light as it is. With
    /// `keeps_pixels` edges are never smoothed and colours are never mixed. One that `is_steady` has
    /// smooth edges already.
    pub(crate) fn apply(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        look: Option<&Look>,
        (light, size, picture): (&wgpu::TextureView, (u32, u32), &wgpu::Texture),
        (keeps_pixels, is_steady): (bool, bool),
        focus: Option<(&wgpu::TextureView, &wgpu::TextureView)>,
    ) {
        let full = (picture.width(), picture.height());
        let spread = look.filter(|look| look.glow > 0.0);
        let gathered = spread.and(focus).map(|(near, _)| {
            let all = create_step(device, LIGHT, size);
            let steps = self.small.get_or_init(|| Small::new(device));
            let sources = [
                (0, wgpu::BindingResource::TextureView(light)),
                (1, wgpu::BindingResource::Sampler(&self.sampler)),
                (2, wgpu::BindingResource::TextureView(near)),
            ];
            fill(device, encoder, &steps.gather, &sources, (&all, 0.0));
            all
        });
        let source = gathered.as_ref().unwrap_or(light);
        let spread = spread.and_then(|_| self.spread(device, encoder, source, size));
        // A picture that is enlarged hides them after that.
        let hides_bands = if keeps_pixels || size != full || is_steady { 0.0 } else { 1.0 };
        let numbers = look.map_or([[0.0; 4]; 3], |look| {
            let [red, green, blue] = look.tint;
            let first = [look.exposure, look.glow, 1.0, hides_bands];
            [first, [red, green, blue, look.contrast], [look.saturation, 0.0, 0.0, 0.0]]
        });
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("look"),
            contents: &to_bytes(numbers.as_flattened()),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let glow = spread.as_ref().unwrap_or(&self.nothing);
        let entries = [
            (0, wgpu::BindingResource::TextureView(light)),
            (1, wgpu::BindingResource::Sampler(&self.sampler)),
            (2, wgpu::BindingResource::TextureView(glow)),
            (3, numbers.as_entire_binding()),
        ];
        let target = picture.create_view(&Default::default());
        let is_smooth = !keeps_pixels && look.is_some_and(|look| look.smooth_edges);
        let small_steps = || self.small.get_or_init(|| Small::new(device));
        if is_steady {
            let steps = small_steps();
            let soft = create_step(device, LIGHT, full);
            fill(device, encoder, &steps.finish, &entries, (&soft, 0.0));
            let source = [(0, wgpu::BindingResource::TextureView(&soft))];
            return fill(device, encoder, &steps.sharpen_light, &source, (&target, 0.0));
        }
        if size != full {
            let steps = small_steps();
            let mut small = create_step(device, LIGHT, size);
            fill(device, encoder, &steps.finish, &entries, (&small, 0.0));
            if is_smooth {
                let smooth = create_step(device, LIGHT, size);
                fill(device, encoder, &steps.edges, &self.source(&small), (&smooth, 0.0));
                small = smooth;
            }
            let large = create_step(device, LIGHT, full);
            let mid = focus.map_or(&target, |(_, mid)| mid);
            for (pipeline, source, target) in
                [(&steps.enlarge, &small, &large), (&steps.sharpen, &large, mid)]
            {
                let source = [(0, wgpu::BindingResource::TextureView(source))];
                fill(device, encoder, pipeline, &source, (target, 0.0));
            }
            if let Some((light, mid)) = focus {
                let [_, sampler, glow, numbers] = entries;
                let light = (0, wgpu::BindingResource::TextureView(light));
                fill(device, encoder, &steps.join, &[light, sampler, glow, numbers], (mid, 1.0));
                fill(device, encoder, &self.edges, &self.source(mid), (&target, 0.0));
            }
            return;
        }
        if !is_smooth {
            return fill(device, encoder, &self.finish, &entries, (&target, 0.0));
        }
        let stepped = create_step(device, COLOR, size);
        fill(device, encoder, &self.finish, &entries, (&stepped, 0.0));
        fill(device, encoder, &self.edges, &self.source(&stepped), (&target, 0.0));
    }

    /// The light around everything, at half the size. Nothing when the picture is too small.
    fn spread(
        &self,
        device: &wgpu::Device,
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
            let half = create_step(device, LIGHT, (width, height));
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
