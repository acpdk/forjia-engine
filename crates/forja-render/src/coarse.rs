use crate::device::Device;
use crate::finish::create_step;
use crate::painter::{DEPTH, LIGHT};
use crate::picture_device::PictureDevice;
use crate::view::{Stage, Views};

/// Draws with a quarter of the pixels what is large and soft, and puts it on the picture.
pub(crate) struct Coarse {
    shrink: wgpu::RenderPipeline,
    join: wgpu::RenderPipeline,
    sources: wgpu::BindGroupLayout,
    /// Takes the place of what `shrink` does not read.
    nothing: [wgpu::TextureView; 2],
}

impl Coarse {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "coarse", include_str!("coarse.wgsl"));
        let depth = wgpu::TextureSampleType::Depth;
        let light = wgpu::TextureSampleType::Float { filterable: false };
        let entries: Vec<_> = (0..)
            .zip([depth, depth, light])
            .map(|(binding, sample_type)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            })
            .collect();
        let sources = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("coarse"),
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("coarse"),
            bind_group_layouts: &[Some(&views.layout), Some(&sources)],
            immediate_size: 0,
        });
        let create = |entry_point, depth_stencil, targets: &[_]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("coarse"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: None,
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let writes = Stage::Depth.depth(true).map(|it| wgpu::DepthStencilState {
            depth_compare: Some(wgpu::CompareFunction::Always),
            ..it
        });
        // As particles do, its alpha says how much of what is behind is left.
        let blend = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::SrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::SrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        });
        Self {
            shrink: create("shrink", writes, &[]),
            join: create("fragment", Stage::Picture.depth(false), &Stage::Picture.targets(blend)),
            nothing: [DEPTH, LIGHT].map(|format| create_step(device, format, (1, 1))),
            sources,
        }
    }

    fn bind(&self, device: &wgpu::Device, views: [&wgpu::TextureView; 3]) -> wgpu::BindGroup {
        let entries: Vec<_> = (0..)
            .zip(views)
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("coarse"),
            layout: &self.sources,
            entries: &entries,
        })
    }

    /// A quarter of the pixels of `depth`, of a picture of `size`, whose camera is in `view`.
    pub(crate) fn shrink(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        (depth, size): (&wgpu::TextureView, (u32, u32)),
    ) -> wgpu::TextureView {
        let small = device.take_step(DEPTH, half_of(size));
        let [no_depth, no_light] = &self.nothing;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("coarse depth"),
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &small,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.shrink);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &self.bind(device, [depth, no_depth, no_light]), &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        small
    }

    /// Draws with `draw` in a clear picture that has the `small` depth. Returns what
    /// [`Coarse::join`] needs to put it on the one with `depth`.
    pub(crate) fn draw(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (depth, small, size): (&wgpu::TextureView, &wgpu::TextureView, (u32, u32)),
        draw: impl FnOnce(&mut wgpu::RenderPass<'_>),
    ) -> wgpu::BindGroup {
        let light = device.take_step(LIGHT, half_of(size));
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("coarse"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &light,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: small,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        draw(&mut pass);
        drop(pass);
        self.bind(device, [depth, small, &light])
    }

    /// Puts it on the picture. The first group of bindings is already there.
    pub(crate) fn join(&self, pass: &mut wgpu::RenderPass<'_>, drawn: &wgpu::BindGroup) {
        pass.set_pipeline(&self.join);
        pass.set_bind_group(1, drawn, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn half_of((width, height): (u32, u32)) -> (u32, u32) {
    (width.div_ceil(2), height.div_ceil(2))
}
