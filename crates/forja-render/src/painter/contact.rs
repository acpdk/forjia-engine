//! The depth from which the contact shade of a picture is measured.

use super::{DEPTH, Painter, Things};
use crate::clean::Samples;
use crate::contact::Contact;
use crate::cull::{self, Target};
use crate::sight::Sight;
use crate::view;

impl Painter {
    /// Measures in `target`, of `size`, the light from all sides that reaches each place.
    pub(super) fn draw_contact(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (views, sight): (&view::Prepared, &Sight),
        (size, target): (wgpu::Extent3d, &wgpu::TextureView),
    ) {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let depth = self.device.take(DEPTH, usage, (size.width, size.height));
        let depth_view = depth.create_view(&Default::default());
        let eye = cull::Eye {
            target: Target::Contact,
            sight,
            matrix: views.matrix,
            size: (size.width, size.height),
        };
        let chosen = self.choose(encoder, things, Some(eye));
        let to = (&depth_view, &views.depth, sight);
        self.draw_depth(encoder, things, to, chosen.as_ref());
        self.shade_contact(encoder, things, views, &depth, target);
    }

    /// The same from the samples of a picture, without drawing anything again.
    pub(super) fn shade_samples(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        views: &view::Prepared,
        samples: &Samples,
        (size, target): (wgpu::Extent3d, &wgpu::TextureView),
    ) {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
        let depth = self.device.take(DEPTH, usage, (size.width, size.height));
        let half = depth.create_view(&Default::default());
        self.clean.write_half_depth(&self.device, encoder, samples, &half);
        self.shade_contact(encoder, things, views, &depth, target);
    }

    fn shade_contact(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        views: &view::Prepared,
        depth: &wgpu::Texture,
        target: &wgpu::TextureView,
    ) {
        let contact = self.contact.get_or_init(|| Contact::new(&self.device, &self.views));
        contact.shade(&self.device, encoder, &views.depth, depth, target, things.rain);
    }
}
