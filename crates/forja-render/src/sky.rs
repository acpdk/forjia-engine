use crate::painter::DEPTH;
use crate::view::{Stage, Views};

/// Draws the sky behind everything.
pub(crate) struct SkyPainter {
    pipeline: wgpu::RenderPipeline,
}

impl SkyPainter {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "sky", include_str!("sky.wgsl"));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &Stage::Picture.targets(None),
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline }
    }

    /// It goes before everything else. The first group of bindings is already there.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.draw(0..3, 0..1);
    }
}
