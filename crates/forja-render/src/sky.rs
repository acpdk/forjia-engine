use crate::device::Device;
use crate::late::{LatePipeline, Shader};
use crate::painter::DEPTH;
use crate::view::{Stage, Views};

/// Draws the sky behind everything.
pub(crate) struct SkyPainter {
    picture: wgpu::RenderPipeline,
    room: wgpu::RenderPipeline,
    clean: LatePipeline,
}

impl SkyPainter {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "sky", include_str!("sky.wgsl"));
        let late = Shader::new(device, "sky", Stage::source(include_str!("sky.wgsl")));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        // In a room the sky sends nothing back, so the shader leaves the second target alone.
        let mut in_room = Stage::Room.targets(None);
        if let Some(Some(share)) = in_room.last_mut() {
            share.write_mask = wgpu::ColorWrites::empty();
        }
        let picture = Stage::Picture.targets(None);
        Self {
            picture: create_pipeline(device, &layout, &shader, (Stage::Picture, &picture)),
            room: create_pipeline(device, &layout, &shader, (Stage::Room, &in_room)),
            clean: LatePipeline::new(&late, {
                let device = device.clone();
                move |shader| {
                    create_pipeline(&device, &layout, shader, (Stage::CleanPicture, &picture))
                }
            }),
        }
    }

    /// It goes before everything else. The first group of bindings is already there.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, stage: Stage) {
        pass.set_pipeline(match stage {
            Stage::Room => &self.room,
            _ if stage.is_clean() => &self.clean,
            _ => &self.picture,
        });
        pass.draw(0..3, 0..1);
    }
}

/// For the targets and the samples of `stage`.
fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    (stage, targets): (Stage, &[Option<wgpu::ColorTargetState>]),
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sky"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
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
        multisample: stage.multisample(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: None,
            compilation_options: Default::default(),
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
