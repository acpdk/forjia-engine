use crate::device::Device;
use crate::painter::DEPTH;
use crate::view::{Stage, Views};

/// Draws the sky behind everything.
pub(crate) struct SkyPainter {
    picture: wgpu::RenderPipeline,
    room: wgpu::RenderPipeline,
}

impl SkyPainter {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "sky", include_str!("sky.wgsl"));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        let pipeline = |targets: &[_]| {
            crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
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
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // In a room the sky sends nothing back, so the shader leaves the second target alone.
        let mut in_room = Stage::Room.targets(None);
        if let Some(Some(share)) = in_room.last_mut() {
            share.write_mask = wgpu::ColorWrites::empty();
        }
        Self { picture: pipeline(&Stage::Picture.targets(None)), room: pipeline(&in_room) }
    }

    /// It goes before everything else. The first group of bindings is already there.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, is_room: bool) {
        pass.set_pipeline(if is_room { &self.room } else { &self.picture });
        pass.draw(0..3, 0..1);
    }
}
