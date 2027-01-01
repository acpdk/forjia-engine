//! Pictures with several samples of each pixel, and what is read of the finished things of a picture.

use super::{Painter, Things, begin_maps, has_sky};
use crate::clean::Samples;
use crate::mirrors::Surfaces;
use crate::sight::Sight;
use crate::view::Stage;
use crate::{Frame, cull};

impl Painter {
    /// Finds how far everything is in the samples of a picture, for what needs it before there is light. `depth` is
    /// for [`Self::choose_seen`].
    pub(super) fn draw_first(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (view, eye): (&wgpu::BindGroup, cull::Eye<'_>),
        depth: &wgpu::TextureView,
    ) -> Samples {
        let samples = self.clean.samples(&self.device, eye.size);
        self.choose_seen(encoder, things, (view, eye), depth);
        // The light comes later; it is here because both are drawn together when nothing needs the depth.
        let load = wgpu::LoadOp::Clear(wgpu::Color::BLACK);
        let light = wgpu::Operations { load, store: wgpu::StoreOp::Discard };
        let of_depth =
            wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store };
        let mut pass = begin_samples(encoder, &samples, light, of_depth);
        pass.set_bind_group(0, view, &[]);
        self.draw_solid(&mut pass, Stage::First, things, eye.sight);
        self.draw_chosen(&mut pass, Stage::First, things, eye.sight);
        drop(pass);
        samples
    }

    /// Lets the graphics card choose from what it may, for [`Self::draw_chosen`], and then `depth` has everything.
    /// Without anything to choose from it does nothing.
    fn choose_seen(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (view, eye): (&wgpu::BindGroup, cull::Eye<'_>),
        depth: &wgpu::TextureView,
    ) {
        if let Some(chosen) = self.choose(encoder, things, Some(eye)) {
            self.draw_depth(encoder, things, (depth, view, eye.sight), Some(&chosen));
        }
    }

    /// Draws what `draw_lit` does with several samples of each pixel. With `has_more` something is going to be drawn over
    /// them, and `light` has their mean. With `has_first` the samples have the depth of [`Self::draw_first`].
    pub(super) fn draw_samples(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        (light, depth): (&wgpu::TextureView, &wgpu::TextureView),
        (view, sight): (&wgpu::BindGroup, &Sight),
        (has_more, eye, [is_begun, has_first]): (bool, cull::Eye<'_>, [bool; 2]),
    ) -> Samples {
        let samples = self.clean.samples(&self.device, eye.size);
        if !has_first {
            self.choose_seen(encoder, things, (view, eye), depth);
        }
        if is_begun {
            self.clean.begin(&self.device, encoder, light, &samples);
        }
        let [r, g, b] = frame.background.map(f64::from);
        let load = match is_begun {
            true => wgpu::LoadOp::Load,
            false => wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
        };
        let store = if has_more { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard };
        let of_depth = if has_first { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(1.0) };
        let of_light = wgpu::Operations { load, store: wgpu::StoreOp::Store };
        let of_depth = wgpu::Operations { load: of_depth, store };
        let mut pass = begin_samples(encoder, &samples, of_light, of_depth);
        pass.set_bind_group(0, view, &[]);
        let stage = Stage::of_picture(frame).clean();
        if !is_begun && has_sky(frame, false) {
            self.sky.draw(&mut pass, stage);
        }
        // Both in one pass when it can be, so that the graphics card of a phone keeps the depth to itself.
        for stage in [Stage::First, stage].into_iter().skip(usize::from(has_first)) {
            self.draw_solid(&mut pass, stage, things, sight);
            self.draw_chosen(&mut pass, stage, things, sight);
        }
        self.models.draw(&mut pass, stage, &things.models, sight, true);
        drop(pass);
        if has_more {
            self.clean.average(&self.device, encoder, &samples, light);
        }
        samples
    }

    /// Writes how each pixel shines, and in `depth` how far everything is in its middle when it is not `known`.
    pub(super) fn draw_shiny(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (view, sight): (&wgpu::BindGroup, &Sight),
        (depth, is_known): (&wgpu::TextureView, bool),
        size: (u32, u32),
    ) -> Surfaces {
        if !is_known {
            let mut pass = begin_maps(encoder, depth, wgpu::LoadOp::Clear(1.0));
            pass.set_bind_group(0, view, &[]);
            // What may not shine. The rest writes its own depth while it says how it shines.
            self.items.draw(&mut pass, Stage::Depth, &things.items, sight);
            self.sprites.draw(&mut pass, Stage::Depth, &things.sprites);
            let sheets = (&self.sprites, sight);
            self.puppets.draw(&mut pass, Stage::Depth, &things.puppets, sheets);
            self.cloths.draw(&mut pass, Stage::Depth, &things.cloths, sight);
        }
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
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                }),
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

fn begin_samples(
    encoder: &mut wgpu::CommandEncoder,
    samples: &Samples,
    light: wgpu::Operations<wgpu::Color>,
    depth: wgpu::Operations<f32>,
) -> wgpu::RenderPass<'static> {
    let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("samples"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &samples.light,
            depth_slice: None,
            resolve_target: None,
            ops: light,
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &samples.depth,
            depth_ops: Some(depth),
            stencil_ops: None,
        }),
        ..Default::default()
    });
    pass.forget_lifetime()
}
