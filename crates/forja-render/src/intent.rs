//! EXPERIMENT: a large depth from a small one.

use crate::painter::DEPTH;

/// Starts a pass that draws in `light`, which has nothing, behind what `small` has in front.
pub(crate) fn begin(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    small: &wgpu::TextureView,
    (light, depth, size): (&wgpu::TextureView, &wgpu::TextureView, (u32, u32)),
    fades: bool,
) -> wgpu::RenderPass<'static> {
    thread_local! {
        static MADE: std::cell::RefCell<Option<(((u32, u32), bool), wgpu::RenderPipeline)>> =
            const { std::cell::RefCell::new(None) };
    }
    let pipeline = MADE.with_borrow_mut(|made| {
        if made.as_ref().is_none_or(|(of, _)| *of != (size, fades)) {
            *made = Some(((size, fades), create(device, size, fades)));
        }
        made.as_ref().map(|(_, it)| it.clone())
    });
    let mut pass = encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("focus"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: light,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        })
        .forget_lifetime();
    if let Some(pipeline) = pipeline {
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("deepen"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(small),
            }],
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
    }
    pass
}

fn create(device: &wgpu::Device, (width, height): (u32, u32), fades: bool) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("deepen.wgsl"));
    let constants = [
        ("WIDTH", f64::from(width)),
        ("HEIGHT", f64::from(height)),
        ("LEFT", if fades { 0.97 } else { 1.0 }),
    ];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("deepen"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vertex"),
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
            module: &shader,
            entry_point: Some("deepen"),
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &constants,
                ..Default::default()
            },
            targets: &[Some(wgpu::ColorTargetState {
                format: crate::painter::LIGHT,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
