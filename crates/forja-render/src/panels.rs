use wgpu::util::DeviceExt;

use crate::Panel;
use crate::frame::to_bytes;

/// Draws boxes of one colour over a finished picture.
pub(crate) struct Panels(wgpu::RenderPipeline);

impl Panels {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("panels.wgsl"));
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let write_mask = wgpu::ColorWrites::ALL;
        Self(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("panels"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask })],
            }),
            multiview_mask: None,
            cache: None,
        }))
    }

    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        panel: &Panel,
        picture: &wgpu::Texture,
    ) {
        let numbers = numbers_of(panel, [picture.width() as f32, picture.height() as f32]);
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("panels"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("panels"),
            layout: &self.0.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: numbers.as_entire_binding() }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("panels"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &picture.create_view(&Default::default()),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.0);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..4, 0..1);
    }
}

/// The shader's `Panel`. Its edges are between pixels, so that none is half covered.
fn numbers_of(panel: &Panel, picture: [f32; 2]) -> [f32; 8] {
    let [[left, top], [width, height]] =
        panel.area.map_or([[0.0; 2], picture], |area| area.pixels(picture));
    let across = |x: f32| x.round() / picture[0] * 2.0 - 1.0;
    let down = |y: f32| 1.0 - y.round() / picture[1] * 2.0;
    let ([r, g, b], alpha) = (panel.color, panel.opacity);
    let (right, bottom) = (across(left + width), down(top + height));
    [across(left), down(top), right, bottom, r * alpha, g * alpha, b * alpha, alpha]
}
