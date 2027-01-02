//! Which shadow maps are drawn again in each picture.

use super::{Maps, Painter, Things, maps_of_lamp};
use crate::Frame;
use crate::kept::{Change, Map};
use crate::slots::KeptLamps;

impl Painter {
    /// Draws in `target` the maps that show something else than what `kept` has, each with its view. They
    /// may be all that the texture has, or only some. Returns whether one was not in the first corner.
    pub(super) fn draw_maps(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        things: &Things<'_>,
        (kept, target, side): (Maps<'_>, &wgpu::TextureView, u32),
        (maps, views, are_all): (Vec<Map>, Vec<&wgpu::BindGroup>, bool),
    ) -> bool {
        let mark = |map: &Map| things.mark(map.matrix, map.side);
        let (changes, are_all) = kept.all.changed(side, &maps, are_all, mark);
        let changed = maps.into_iter().zip(views).zip(changes);
        let changed: Vec<_> = changed
            .filter(|(_, change)| *change != Change::None)
            .map(|((map, view), change)| (map, view, change))
            .collect();
        let is_after_first = changed.iter().any(|(map, ..): &(Map, _, _)| map.corner != (0, 0));
        self.draw_changed(encoder, things, (target, kept.still, are_all), changed);
        is_after_first
    }

    /// Draws the maps of the lamps whose turn it is, when they are many, if they show something else.
    pub(super) fn draw_kept_lamps(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        lamps: &KeptLamps,
    ) {
        let maps: Vec<Map> = lamps.due.iter().flat_map(maps_of_lamp).collect();
        let mark = |map: &Map| things.mark(map.matrix, map.side);
        let (changes, are_all) = self.lamp_maps.changed(0, &maps, lamps.is_first, mark);
        let changed = maps.into_iter().zip(changes).filter(|(_, change)| *change != Change::None);
        let (changed, changes): (Vec<Map>, Vec<Change>) = changed.unzip();
        let views = self.views.prepare_kept(&self.device, &self.queue, frame, &changed);
        let target = self.views.lamp_shadows(&self.device);
        let changed = changed.into_iter().zip(&views).zip(changes);
        let changed = changed.map(|((map, view), change)| (map, view, change)).collect();
        self.draw_changed(encoder, things, (target, &self.still_lamp_maps, are_all), changed);
    }
}
