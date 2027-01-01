//! Pictures with several samples of each pixel, and what is read of the finished things of a picture.

use super::{Painter, Things, begin_again, has_sky};
use crate::clean::Samples;
use crate::mirrors::Surfaces;
use crate::sight::Sight;
use crate::soft::Soft;
use crate::view::Stage;
use crate::{Frame, cull};

impl Painter {
    /// Draws what `draw_lit` does with several samples of each pixel. With `has_more` something is going to be drawn over
    /// them, and `light` has their mean.
    pub(super) fn draw_samples(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        (light, depth): (&wgpu::TextureView, &wgpu::TextureView),
        (view, sight): (&wgpu::BindGroup, &Sight),
        (has_more, eye, is_begun): (bool, cull::Eye<'_>, bool),
    ) -> Samples {
        let samples = self.clean.samples(&self.device, eye.size);
        let chosen = self.choose(encoder, things, Some(eye));
        // What shines is drawn again where it is the nearest in the middle of the pixel, and the graphics
        // card chooses the rest by this depth.
        if things.small.is_some() || chosen.is_some() {
            self.draw_depth(encoder, things, (depth, view, sight), chosen.as_ref());
        }
        if is_begun {
            self.clean.begin(&self.device, encoder, light, &samples);
        }
        let [r, g, b] = frame.background.map(f64::from);
        let load = match is_begun {
            true => wgpu::LoadOp::Load,
            false => wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
        };
        let has_soft = things.are_soft(sight);
        let store =
            if has_more || has_soft { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("samples"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &samples.light,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &samples.depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, view, &[]);
        let stage = Stage::of_picture(frame).clean();
        if !is_begun && has_sky(frame, false) {
            self.sky.draw(&mut pass, stage);
        }
        // All in one pass, so that the graphics card of a phone keeps the depth to itself.
        for stage in [Stage::First, stage] {
            self.draw_solid(&mut pass, stage, things, sight);
            if chosen.is_some() {
                self.draw_chosen(&mut pass, stage, things, sight);
            }
        }
        if has_soft {
            drop(pass);
            self.end_stage(encoder, "things");
            self.draw_soft(encoder, things, (view, sight), (&samples.light, &samples.depth));
            self.end_stage(encoder, "light under surfaces");
            pass = begin_again(encoder, &samples.light, &samples.depth);
            pass.set_bind_group(0, view, &[]);
        }
        self.models.draw(&mut pass, stage, &things.models, sight, true);
        drop(pass);
        if has_more {
            self.clean.average(&self.device, encoder, &samples, light);
        }
        samples
    }

    /// Draws what light goes into, in `target` and `depth`, which have the other solid things.
    pub(super) fn draw_soft(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (view, sight): (&wgpu::BindGroup, &Sight),
        (target, depth): (&wgpu::TextureView, &wgpu::TextureView),
    ) {
        let soft = self.soft.get_or_init(|| Soft::new(&self.device, &self.views));
        let textures = soft.textures(&self.device, target);
        let stage = if textures.has_samples() { Stage::CleanSoft } else { Stage::Soft };
        let [under, colors] = textures.apart();
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        let targets = [(target, wgpu::LoadOp::Load), (under, clear), (colors, clear)];
        let targets = targets.map(|(view, load)| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("soft"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, view, &[]);
        things.coats.draw(&mut pass, stage, sight);
        self.models.draw(&mut pass, stage, &things.models, sight, false);
        drop(pass);
        soft.spread(&self.device, encoder, view, (&textures, depth), target);
    }

    /// Writes how each pixel shines. `depth` has everything.
    pub(super) fn draw_shiny(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (view, sight): (&wgpu::BindGroup, &Sight),
        depth: &wgpu::TextureView,
        size: (u32, u32),
    ) -> Surfaces {
        let surfaces = Surfaces::new(&self.device, size);
        let targets = [&surfaces.normals, &surfaces.shares].map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shiny"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, view, &[]);
        things.coats.draw(&mut pass, Stage::Shiny, sight);
        self.models.draw(&mut pass, Stage::Shiny, &things.models, sight, false);
        self.cloths.draw(&mut pass, Stage::Shiny, &things.cloths, sight);
        self.draw_chosen(&mut pass, Stage::Shiny, things, sight);
        drop(pass);
        surfaces
    }
}
