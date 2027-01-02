//! How the passes that draw over a picture and in the maps of the shadows begin.

use crate::kept::Map;
use crate::sight::Sight;

/// Goes on drawing over what `light` has, behind the things that are nearer in `depth`.
pub(crate) fn begin_again<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    light: &wgpu::TextureView,
    depth: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    begin_over(encoder, light, depth, wgpu::LoadOp::Load)
}

pub(super) fn begin_over<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    light: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("particles"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: light,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            // It is only read, by the shaders too.
            depth_ops: None,
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

pub(crate) fn begin_maps<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<f32>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("shadows"),
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: target,
            depth_ops: Some(wgpu::Operations { load, store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

/// What is seen in a map.
pub(super) fn sight_in(map: &Map) -> Sight {
    Sight::new(map.matrix, map.side)
}

/// Draws only in the place of a map from now on.
pub(super) fn enter(pass: &mut wgpu::RenderPass<'_>, map: &Map) {
    let ((left, top), side) = (map.corner, map.side as f32);
    pass.set_viewport(left as f32, top as f32, side, side, 0.0, 1.0);
}
