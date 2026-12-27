use crate::painter::LIGHT;
use crate::view::{Stage, Views};

/// Draws a dark line around the things of a drawing.
pub(crate) struct Ink(wgpu::RenderPipeline);

impl Ink {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "ink", include_str!("ink.wgsl"));
        let depths = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ink"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ink"),
            bind_group_layouts: &[Some(&views.layout), Some(&depths)],
            immediate_size: 0,
        });
        let blend = Some(wgpu::BlendState::ALPHA_BLENDING);
        let write_mask = wgpu::ColorWrites::COLOR;
        Self(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ink"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: LIGHT, blend, write_mask })],
            }),
            multiview_mask: None,
            cache: None,
        }))
    }

    /// Draws on `light` the lines of a picture with this `depth`, whose camera is in `view`.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        (depth, light): (&wgpu::TextureView, &wgpu::TextureView),
    ) {
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ink"),
            layout: &self.0.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(depth),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ink"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: light,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.0);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &bindings, &[]);
        pass.draw(0..3, 0..1);
    }
}
