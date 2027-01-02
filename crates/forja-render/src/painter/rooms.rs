//! What rooms reflect, drawn whole or in the parts whose turn it is, and the light prepared for them.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::{Painter, Things, begin_again};
use crate::reflections;
use crate::sight::Sight;
use crate::spread::RoomPart;
use crate::summed::Adder;
use crate::view::{RoomView, Stage};
use crate::world::Around;
use crate::{Frame, Item};

impl Painter {
    /// The light that was computed before the game is played, if the scene has it.
    pub(super) fn light_prepared(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        is_alone: bool,
    ) -> Option<&Around> {
        let look = frame.look.as_ref().filter(|look| look.bounced_light)?;
        // The light of a flat level bounces across x and y instead.
        if Stage::bounces_flat(frame) {
            return None;
        }
        let light = self.prepared.get(look.prepared_light.as_ref()?)?;
        let adder = self.adder.get_or_init(|| Adder::new(&self.device));
        Some(light.light(&self.device, encoder, adder, (frame, is_alone)))
    }

    /// Draws what is seen from the middle of each room that changed, shared out between `spread` pictures.
    pub(super) fn draw_rooms(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        (rooms, spread, prepared): (&[Item], u32, Option<&Around>),
        view_of: impl Fn(&Item) -> RoomView,
    ) {
        if rooms.is_empty() {
            return;
        }

        let marks = rooms.iter().map(|it| (*it, self.mark_of_room(things, &view_of(it))));
        for (index, part) in self.reflections().turns.next(&marks.collect::<Vec<_>>(), spread) {
            let Some(room) = rooms.get(index) else { continue };
            let index = u32::try_from(index).unwrap_or(0);
            self.draw_room(encoder, frame, things, (index, room, view_of(room)), (&part, prepared));
            self.has_shared.set(true);
            self.end_stage(encoder, "rooms");
        }
        // Flames change in every picture, but not what is behind them.
        let marks: Vec<_> = rooms.iter().map(|it| self.mark_of_flames(things, it)).collect();
        for index in self.reflections().turns.flames(&marks) {
            let Some(room) = rooms.get(index) else { continue };
            let index = u32::try_from(index).unwrap_or(0);
            self.draw_flames(encoder, frame, things, (index, room, view_of(room)), prepared);
            self.end_stage(encoder, "rooms");
        }
    }

    /// A number that changes with the flames that a room sees, and 0 when it sees none.
    fn mark_of_flames(&self, things: &Things<'_>, room: &Item) -> u64 {
        let sights = reflections::faces_of(room).map(|it| Sight::new(it, reflections::SIDE));
        if !sights.iter().any(|it| things.particles.are_seen(it)) {
            return 0;
        }
        let mut hasher = DefaultHasher::new();
        sights.iter().for_each(|it| things.particles.mark(it, &mut hasher));
        hasher.finish().max(1)
    }

    /// A number that changes with what a room shows.
    fn mark_of_room(&self, things: &Things<'_>, room: &RoomView) -> u64 {
        let mut hasher = DefaultHasher::new();
        room.mark(&mut hasher);
        for matrix in room.matrices() {
            things.mark(matrix, reflections::SIDE).hash(&mut hasher);
        }
        for corner in room.kept_corners() {
            self.lamp_maps.mark_at(corner).hash(&mut hasher);
        }
        for matrix in room.faces {
            let sight = Sight::new(matrix, reflections::SIDE);
            things.labels.mark(&sight, &mut hasher);
        }
        hasher.finish()
    }

    /// Does some of the work of what a room reflects.
    fn draw_room(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        (index, item, room): (u32, &Item, RoomView),
        (part, prepared): (&RoomPart, Option<&Around>),
    ) {
        let reflections = self.reflections();
        let (matrices, sun_map) = (room.faces, room.sun_map);
        let bounces = reflections.first_bounces(&self.device);
        let of_room = (item, &bounces, prepared);
        let (faces, relight, shadows) =
            self.views.prepare_room(&self.device, &self.queue, frame, of_room, room);
        if !part.sides.is_empty() {
            let sun_map: Vec<_> = sun_map.into_iter().map(|map| (map, true)).collect();
            self.draw_sun_shadows(encoder, things, (&sun_map, &shadows));
            self.draw_lamp_shadows(encoder, things, &shadows);
        }
        let sides = (0..).zip(&faces).zip(matrices);
        for ((face, view), matrix) in sides.skip(part.sides.start).take(part.sides.len()) {
            let [light, share, depth] = reflections.side(&self.device, (index, face));
            let sight = Sight::new(matrix, reflections::SIDE);
            let targets = (&light, Some(&share), &depth);
            let mut pass =
                self.draw_lit(encoder, frame, things, targets, (view, &sight), (true, None, false));
            self.labels.draw(&mut pass, Stage::Room, (&things.labels, things.labels.all()));
        }
        // First bounces the light that comes straight, and then also what that leaves everywhere.
        if part.bounces {
            reflections.bounce(&self.device, encoder, (index, item, false));
            reflections.relight(&self.device, encoder, (index, &relight));
        }
        if part.is_last {
            reflections.bounce(&self.device, encoder, (index, item, true));
        }
    }

    /// Joins what a room sees to all sides, with the flames over it. They are seen in the reflections, but the
    /// light of a fire comes from its lamp.
    fn draw_flames(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        things: &Things<'_>,
        (index, item, room): (u32, &Item, RoomView),
        prepared: Option<&Around>,
    ) {
        let reflections = self.reflections();
        let sights = room.faces.map(|it| Sight::new(it, reflections::SIDE));
        let has_flames = sights.iter().any(|it| things.particles.are_seen(it));
        if has_flames {
            let bounces = reflections.first_bounces(&self.device);
            let of_room = (item, &bounces, prepared);
            let (faces, ..) =
                self.views.prepare_room(&self.device, &self.queue, frame, of_room, room);
            reflections.begin_flames(&self.device, encoder, index);
            for ((face, view), sight) in (0..).zip(&faces).zip(&sights) {
                if !things.particles.are_seen(sight) {
                    continue;
                }
                let [light, depth] = reflections.side_with_flames(&self.device, (index, face));
                let mut pass = begin_again(encoder, &light, &depth);
                pass.set_bind_group(0, view, &[]);
                let all = (&things.particles, things.particles.all());
                self.particles.draw(&self.device, (&mut pass, Stage::Room), all, &depth);
            }
        }
        reflections.join(&self.device, encoder, (index, has_flames));
    }
}
