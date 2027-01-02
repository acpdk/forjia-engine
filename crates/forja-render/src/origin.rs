use glam::Vec3;

use crate::{Frame, Item};

/// Metres from one place from which a picture may be measured to the next. In the half of it that is
/// around the origin of the level nothing changes, and from there a graphics card loses less than a
/// millimetre.
const STEP: f32 = 16_384.0;

impl Frame {
    /// The same picture, measured from a place near its camera: far from the origin a graphics card
    /// loses the millimetres, and shows cracks between things.
    #[must_use]
    pub fn measured_from_near(self) -> Self {
        let origin = self.origin();
        if origin == Vec3::ZERO { self } else { self.measured_from(origin) }
    }

    fn origin(&self) -> Vec3 {
        // The places of that light are in its file.
        if self.look.as_ref().is_some_and(|look| look.prepared_light.is_some()) {
            return Vec3::ZERO;
        }
        let nearest = (Vec3::from(self.camera.position) / STEP).round() * STEP;
        let has_heights = self.fog.as_ref().is_some_and(|fog| fog.height.is_some());
        if has_heights { nearest.with_y(0.0) } else { nearest }
    }

    fn measured_from(mut self, origin: Vec3) -> Self {
        // Every field is named, so that a new one is not forgotten.
        let Self {
            background: _,
            camera,
            sun: _,
            sky: _,
            fog: _,
            look: _,
            quality: _,
            focused,
            items,
            coats,
            fills,
            models,
            groups,
            pieces,
            sprites,
            puppets,
            maps,
            lamps,
            rooms,
            waters,
            pools,
            ripples,
            effects,
            wind: _,
            smokes,
            smoke_holes,
            cloths,
            hairs,
            labels,
            texts: _,
            tick: _,
            tick_seconds: _,
        } = &mut self;
        let all = focused.iter_mut().chain(items).chain(rooms);
        let all = all.chain(coats.iter_mut().chain(fills).map(|it| &mut it.item));
        let all = all.chain(models.iter_mut().map(|it| &mut it.item));
        let all = all.chain(groups.iter_mut().map(|it| &mut it.model.item));
        let all = all.chain(pieces.iter_mut().map(|it| &mut it.item));
        let all = all.chain(sprites.iter_mut().map(|it| &mut it.item));
        let all = all.chain(puppets.iter_mut().map(|it| &mut it.item));
        let all = all.chain(maps.iter_mut().map(|it| &mut it.item));
        let all = all.chain(lamps.iter_mut().map(|it| &mut it.item));
        let all = all.chain(waters.iter_mut().map(|it| &mut it.item));
        let all = all.chain(pools.iter_mut().map(|it| &mut it.item));
        let all = all.chain(effects.iter_mut().map(|it| &mut it.item));
        let all = all.chain(cloths.iter_mut().map(|it| &mut it.item));
        let all = all.chain(hairs.iter_mut().map(|it| &mut it.item));
        let all = all.chain(labels.iter_mut().map(|it| &mut it.item));
        let shift = |place: &mut [f32; 3]| *place = (Vec3::from(*place) - origin).into();
        all.for_each(|Item { position, .. }| shift(position));
        let places = [&mut camera.position, &mut camera.target].into_iter();
        let places = places.chain(ripples.iter_mut().map(|it| &mut it.position));
        let places = places.chain(smokes.iter_mut().map(|it| &mut it.corner));
        let holes = smoke_holes.iter_mut().flat_map(|it| [&mut it.from, &mut it.to]);
        let places = places.chain(holes);
        let places = places.chain(cloths.iter_mut().flat_map(|it| &mut it.points));
        let places = places.chain(hairs.iter_mut().flat_map(|it| &mut it.points));
        let trails = effects.iter_mut().flat_map(|it| &mut it.trail);
        places.chain(trails.map(|it| &mut it.position)).for_each(shift);
        self
    }
}
