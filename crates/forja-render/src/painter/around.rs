//! The light that bounces around the camera.

use super::Painter;
use crate::things::Thing;
use crate::view::Stage;
use crate::world::{Around, World};
use crate::{Frame, Item};

impl Painter {
    /// The light that arrives from all sides around the camera, if the scene asks for it.
    pub(super) fn light_world(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (frame, is_alone, spread): (&Frame, bool, u32),
        shapes: &[Item],
    ) -> Option<Around> {
        if Stage::of_picture(frame) != Stage::Around {
            return None;
        }
        let world = self.world.get_or_init(|| World::new(&self.device, &self.views));
        let coats = self.coats.solid(frame).map(|it| it.item);
        let shapes = shapes.iter().copied().chain(coats).chain(frame.boxes_of_pieces());
        let shapes = shapes.map(|item| Thing::of_shape(&item));
        let things = shapes.chain(self.models.things(frame)).collect();
        let things = (things, self.models.fields(&self.device));
        let around = world.light(
            (&self.device, &self.queue),
            encoder,
            &self.views,
            (frame, is_alone, spread),
            things,
        );
        self.has_shared.set(self.has_shared.get() || world.is_working());
        Some(around)
    }
}
