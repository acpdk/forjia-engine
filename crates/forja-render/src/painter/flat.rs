//! The light that bounces in a flat level, as part of a picture.

use forja_schema::Camera;

use super::{DEPTH, Painter, Things};
use crate::Frame;
use crate::flat_bounces::{self, FlatBounces, Region};
use crate::flat_shadows::FlatMaps;
use crate::view::Stage;
use crate::world::Around;

impl Painter {
    /// The light that bounces across x and y in a flat level, if the scene asks for it.
    pub(super) fn light_flat(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (frame, is_alone): (&Frame, bool),
        (camera, size): (&Camera, (u32, u32)),
        things: &Things<'_>,
        flat: &FlatMaps,
    ) -> Option<Around> {
        if !Stage::bounces_flat(frame) {
            return None;
        }
        let bounces = self.flat_bounces.get_or_init(|| FlatBounces::new(&self.device));
        // It has no pixels of its own, so it is shared out in pixel art too.
        let spread = if is_alone { 1 } else { frame.quality.spread };
        if is_alone {
            bounces.forget();
        }
        let region = Region::new(camera, size);
        let draw = |region: &Region, stage, light: &Around, encoder: &mut wgpu::CommandEncoder| {
            let (camera, size) = (region.camera(), region.cells);
            let view = (&camera, size);
            let view = self.views.bind_flat(&self.device, &self.queue, frame, view, (flat, light));
            let depth =
                self.create_texture(DEPTH, wgpu::TextureUsages::empty(), &[], size.0, size.1);
            let depth = depth.create_view(&Default::default());
            let map = region.create_map(&self.device);
            let mut pass = begin_blockers(encoder, &flat_bounces::level(&map, 0), &depth);
            pass.set_bind_group(0, &view, &[]);
            self.sprites.draw_all(&mut pass, stage, &things.sprites);
            drop(pass);
            map
        };
        let mark = self.sprites.mark_flat((frame, &things.sprites), &region);
        let (light, has_work) = bounces.follow(
            &self.device,
            encoder,
            (frame, camera, size),
            (region, mark, spread),
            &draw,
        );
        self.has_shared.set(self.has_shared.get() || has_work);
        Some(light)
    }
}

/// Begins to draw what stops the light of a flat level.
fn begin_blockers<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    light: &wgpu::TextureView,
    depth: &wgpu::TextureView,
) -> wgpu::RenderPass<'a> {
    let load = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("blockers"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: light,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: None,
        }),
        ..Default::default()
    })
}
