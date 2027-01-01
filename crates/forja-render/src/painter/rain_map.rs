use super::{Maps, Painter, Things};
use crate::Frame;
use crate::kept::Map;
use crate::rain::FromAbove;

impl Painter {
    /// Draws what the rain sees from above, if it changed.
    pub(super) fn draw_rain_map(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        map: Map,
    ) -> FromAbove<'_> {
        let target = self.rain.texture(&self.device);
        let views = self.views.prepare_kept(&self.device, &self.queue, frame, &[map]);
        let kept = (Maps { all: &self.rain.all, still: &self.rain.still }, target, map.side);
        self.draw_maps(encoder, things, kept, (vec![map], views.iter().collect(), true));
        self.end_stage(encoder, "rain map");
        (target, map.matrix)
    }
}
