//! Pictures that are clean on their own, from four samples of each pixel and with nothing of the
//! pictures before.

use std::cell::{OnceCell, RefCell};

use crate::finish::{create_pipeline, fill};
use crate::painter::{DEPTH, LIGHT, begin_maps};
use crate::picture_device::PictureDevice;
use crate::view::SAMPLES;

/// Makes one picture of the samples of another.
#[derive(Default)]
pub(crate) struct Clean {
    /// Made with the first picture that needs them.
    pipelines: OnceCell<Pipelines>,
    /// Where the samples go. To make something so large again for each picture takes longer than to draw
    /// in it.
    samples: RefCell<Option<Samples>>,
}

struct Pipelines {
    begin: wgpu::RenderPipeline,
    average: wgpu::RenderPipeline,
    depth: wgpu::RenderPipeline,
    half_depth: wgpu::RenderPipeline,
    as_large: wgpu::RenderPipeline,
    enlarged: wgpu::RenderPipeline,
    with_more: wgpu::RenderPipeline,
}

/// The light of each sample, and how far it is.
#[derive(Clone)]
pub(crate) struct Samples {
    size: (u32, u32),
    pub(crate) light: wgpu::TextureView,
    pub(crate) depth: wgpu::TextureView,
}

/// What was drawn over the mean of the samples.
pub(crate) struct More<'a> {
    pub(crate) light: &'a wgpu::TextureView,
    /// How far things are before and after it.
    pub(crate) depths: [&'a wgpu::TextureView; 2],
}

impl Clean {
    /// Where to draw a picture of `size`.
    pub(crate) fn samples(&self, device: &wgpu::Device, size: (u32, u32)) -> Samples {
        let mut kept = self.samples.borrow_mut();
        let samples = kept.take().filter(|it| it.size == size);
        let create = |format| create_samples(device, format, size);
        let samples =
            samples.unwrap_or_else(|| Samples { size, light: create(LIGHT), depth: create(DEPTH) });
        kept.insert(samples).clone()
    }

    /// Gives all the samples of each pixel what `light` has there.
    pub(crate) fn begin(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        light: &wgpu::TextureView,
        samples: &Samples,
    ) {
        let light = wgpu::BindingResource::TextureView(light);
        let begin = &self.pipelines(device).begin;
        fill(device, encoder, begin, &[(2, light)], (&samples.light, 0.0));
    }

    /// Writes in `light` the mean of the samples of each pixel, to draw over it.
    pub(crate) fn average(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        samples: &Samples,
        light: &wgpu::TextureView,
    ) {
        let samples = wgpu::BindingResource::TextureView(&samples.light);
        fill(device, encoder, &self.pipelines(device).average, &[(0, samples)], (light, 0.0));
    }

    /// Writes in `depth` how far each pixel is for what is drawn over it.
    pub(crate) fn write_depth(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        samples: &Samples,
        depth: &wgpu::TextureView,
    ) {
        write_depth(device, encoder, &self.pipelines(device).depth, samples, depth);
    }

    /// Writes in `half`, with half of the width and height, how far the middle of each of its pixels is.
    pub(crate) fn write_half_depth(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        samples: &Samples,
        half: &wgpu::TextureView,
    ) {
        write_depth(device, encoder, &self.pipelines(device).half_depth, samples, half);
    }

    /// The final picture, of `size`.
    pub(crate) fn finish(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (samples, more): (&Samples, Option<More<'_>>),
        size: (u32, u32),
    ) -> wgpu::TextureView {
        let whole = device.take_step(LIGHT, size);
        let pipelines = self.pipelines(device);
        let mut views = vec![&samples.light];
        let pipeline = if let Some(More { light, depths: [before, after] }) = more {
            views.extend([&samples.depth, light, before, after]);
            &pipelines.with_more
        } else if samples.size == size {
            &pipelines.as_large
        } else {
            &pipelines.enlarged
        };
        let views = views.into_iter().map(wgpu::BindingResource::TextureView);
        fill(device, encoder, pipeline, &(0..).zip(views).collect::<Vec<_>>(), (&whole, 0.0));
        whole
    }

    fn pipelines(&self, device: &wgpu::Device) -> &Pipelines {
        self.pipelines.get_or_init(|| {
            let shader = device.create_shader_module(wgpu::include_wgsl!("clean.wgsl"));
            let pipeline = |entry_point, samples| {
                create_pipeline(device, (&shader, entry_point, &[]), LIGHT, (None, samples))
            };
            Pipelines {
                begin: pipeline("begin", SAMPLES),
                average: pipeline("average", 1),
                depth: create_depth(device, &shader, "depth"),
                half_depth: create_depth(device, &shader, "half_depth"),
                as_large: pipeline("as_large", 1),
                enlarged: pipeline("enlarged", 1),
                with_more: pipeline("with_more", 1),
            }
        })
    }
}

/// Draws `depth` from that of the samples.
fn write_depth(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    samples: &Samples,
    depth: &wgpu::TextureView,
) {
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("samples"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::TextureView(&samples.depth),
        }],
    });
    let mut pass = begin_maps(encoder, depth, wgpu::LoadOp::Clear(1.0));
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.draw(0..3, 0..1);
}

fn create_depth(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    entry_point: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("depth of samples"),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry_point),
            compilation_options: Default::default(),
            targets: &[],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_samples(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("samples"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
