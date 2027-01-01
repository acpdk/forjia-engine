//! Light that goes into things and comes out beside, such as in skin, wax or marble.

use std::cell::RefCell;

use crate::clean::create_samples;
use crate::device::Device;
use crate::finish::create_step;
use crate::painter::{DEPTH, LIGHT};
use crate::reflections::SHARE;
use crate::view::{SAMPLES, Stage, Views};

/// Bindings of the light, the smaller one, the colours and the depth, for the pixels.
const PIXELS: &[u32] = &[0, 1, 2, 3];
/// The same for the light, the colours and the depth of each sample.
const OF_SAMPLES: &[u32] = &[4, 5, 6];
const PIXELS_AND_SAMPLES: &[u32] = &[0, 1, 2, 3, 4];

/// The light that went into each pixel of a picture, and what it takes to spread it.
#[derive(Clone)]
pub(crate) struct Textures {
    size: (u32, u32),
    light: wgpu::TextureView,
    colors: wgpu::TextureView,
    /// In half of the pixels to each side.
    small: [wgpu::TextureView; 2],
    samples: Option<OfSamples>,
}

/// The light and the colours of each sample, and how far each pixel that has them is.
#[derive(Clone)]
struct OfSamples {
    light: wgpu::TextureView,
    colors: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl Textures {
    fn new(device: &wgpu::Device, size: (u32, u32), has_samples: bool) -> Self {
        let (width, height) = size;
        let half = (width.div_ceil(2), height.div_ceil(2));
        Self {
            size,
            light: create_step(device, LIGHT, size),
            colors: create_step(device, SHARE, size),
            small: [(); 2].map(|()| create_step(device, LIGHT, half)),
            samples: has_samples.then(|| OfSamples {
                light: create_samples(device, LIGHT, size),
                colors: create_samples(device, SHARE, size),
                depth: create_step(device, DEPTH, size),
            }),
        }
    }

    pub(crate) fn has_samples(&self) -> bool {
        self.samples.is_some()
    }

    /// Where to draw the light that goes into things, and their colours.
    pub(crate) fn apart(&self) -> [&wgpu::TextureView; 2] {
        self.samples
            .as_ref()
            .map_or([&self.light, &self.colors], |samples| [&samples.light, &samples.colors])
    }
}

/// Spreads the light that goes into things.
pub(crate) struct Soft {
    /// Joins the samples of each pixel.
    gather: Step,
    /// To a small picture and along each of its sides.
    small: [Step; 3],
    come_out: Step,
    come_out_of_samples: Step,
    /// To make something so large again for each picture takes longer than to draw in it.
    textures: RefCell<Option<Textures>>,
}

struct Step {
    bindings: &'static [u32],
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
}

impl Soft {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "soft", include_str!("soft.wgsl"));
        let step = |name, bindings, targets: &[_], count| {
            Step::new(device, views, &shader, (name, bindings, targets, count))
        };
        let light = Some(wgpu::ColorTargetState::from(LIGHT));
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let blend = Some(wgpu::BlendState { color: add, alpha: add });
        let more = [Some(wgpu::ColorTargetState { blend, ..LIGHT.into() })];
        let spread = std::slice::from_ref(&light);
        Self {
            gather: step("gather", OF_SAMPLES, &[light.clone(), Some(SHARE.into())], 1),
            small: ["shrink", "across", "down"].map(|name| step(name, PIXELS, spread, 1)),
            come_out: step("come_out", PIXELS, &more, 1),
            come_out_of_samples: step("come_out_of_samples", PIXELS_AND_SAMPLES, &more, SAMPLES),
            textures: RefCell::default(),
        }
    }

    /// What it takes to spread the light in the picture `target`.
    pub(crate) fn textures(&self, device: &wgpu::Device, target: &wgpu::TextureView) -> Textures {
        let target = target.texture();
        let (size, has_samples) = ((target.width(), target.height()), target.sample_count() > 1);
        let mut kept = self.textures.borrow_mut();
        let textures = kept.take().filter(|it| it.size == size && it.has_samples() == has_samples);
        kept.insert(textures.unwrap_or_else(|| Textures::new(device, size, has_samples))).clone()
    }

    /// Adds to the picture `target` the light that comes out of what `textures` has. `depth` is that of the picture,
    /// and its camera is in `view`.
    pub(crate) fn spread(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        (textures, depth): (&Textures, &wgpu::TextureView),
        target: &wgpu::TextureView,
    ) {
        let Textures { light, colors, small: [one, other], samples, .. } = textures;
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let mut run = |step: &Step, sources: &[&wgpu::TextureView], targets: &[_], depth| {
            step.run(device, encoder, (view, sources), (targets, depth));
        };
        let (come_out, depth) = match samples {
            Some(of) => {
                let targets = [(light, clear), (colors, clear)];
                let sources = [&of.light, &of.colors, depth];
                run(&self.gather, &sources, &targets, Some(&of.depth));
                (&self.come_out_of_samples, &of.depth)
            }
            None => (&self.come_out, depth),
        };
        for (step, (from, to)) in self.small.iter().zip([(other, one), (one, other), (other, one)])
        {
            run(step, &[light, from, colors, depth], &[(to, clear)], None);
        }
        let mut sources = vec![light, one, colors, depth];
        sources.extend(samples.as_ref().map(|of| &of.light));
        run(come_out, &sources, &[(target, wgpu::LoadOp::Load)], None);
    }
}

impl Step {
    /// The one that runs `name` of `shader` with `bindings`, on a picture with `count` samples of each pixel.
    fn new(
        device: &wgpu::Device,
        views: &Views,
        shader: &wgpu::ShaderModule,
        (name, bindings, targets, count): (
            &'static str,
            &'static [u32],
            &[Option<wgpu::ColorTargetState>],
            u32,
        ),
    ) -> Self {
        let entries = bindings.iter().map(|binding| wgpu::BindGroupLayoutEntry {
            binding: *binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: match binding {
                    3 | 6 => wgpu::TextureSampleType::Depth,
                    _ => wgpu::TextureSampleType::Float { filterable: false },
                },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: *binding > 3,
            },
            count: None,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(name),
            entries: &entries.collect::<Vec<_>>(),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: &[Some(&views.layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(name),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: (bindings == OF_SAMPLES).then(|| wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState { count, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { bindings, layout, pipeline }
    }

    /// Fills `targets`, and `depth` if it has one, from `sources`, one for each of its bindings.
    fn run(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (view, sources): (&wgpu::BindGroup, &[&wgpu::TextureView]),
        (targets, depth): (
            &[(&wgpu::TextureView, wgpu::LoadOp<wgpu::Color>)],
            Option<&wgpu::TextureView>,
        ),
    ) {
        let entries =
            self.bindings.iter().zip(sources).map(|(binding, view)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
        let sources = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("soft"),
            layout: &self.layout,
            entries: &entries.collect::<Vec<_>>(),
        });
        let targets = targets.iter().map(|(view, load)| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: *load, store: wgpu::StoreOp::Store },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("soft"),
            color_attachments: &targets.collect::<Vec<_>>(),
            depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &sources, &[]);
        pass.draw(0..3, 0..1);
    }
}
