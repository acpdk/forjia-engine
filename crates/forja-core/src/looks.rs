use std::collections::{BTreeMap, BTreeSet};

use forja_schema::{Look, Scene, SlowThing};

use crate::{Body, World};

/// What is ready since the level started, to say what the rules turned on or made appear without it being
/// in its scene.
#[derive(Clone, Debug, Default)]
pub(crate) struct Looks {
    /// The effects of `look`. Nothing for a pixel art level, which goes without the ones that take a while.
    ready: Option<BTreeSet<&'static str>>,
    things: BTreeSet<SlowThing>,
    pub(crate) late: BTreeMap<&'static str, u64>,
    pub(crate) late_things: BTreeMap<SlowThing, u64>,
}

impl From<&Scene> for Looks {
    fn from(scene: &Scene) -> Self {
        let looks = scene.look.iter().chain(&scene.other_looks);
        let ready = scene.pixels.is_none().then(|| looks.flat_map(Look::slow_to_start).collect());
        Self { ready, things: scene.slow_things(), ..Self::default() }
    }
}

impl Body {
    fn slow_things(&self) -> impl Iterator<Item = SlowThing> {
        let things = [
            (SlowThing::Water, self.water.is_some()),
            (SlowThing::Pools, self.pool.is_some()),
            (SlowThing::Smoke, self.smoke.is_some()),
            (SlowThing::Cloth, self.cloth.is_some()),
            (SlowThing::Hair, self.hair.is_some()),
            (SlowThing::Labels, self.label.is_some()),
            (SlowThing::Rooms, self.room),
        ];
        SlowThing::of(things, self.lamp.as_ref())
    }
}

impl<S> World<S> {
    fn slow_things(&self) -> impl Iterator<Item = SlowThing> {
        let level =
            [(SlowThing::SunShadows, self.sun.shadows), (SlowThing::Fog, self.fog.is_some())];
        SlowThing::among(level).chain(self.bodies.values().flat_map(Body::slow_things))
    }

    /// Another level, or a saved game, begins: its first picture shows what there is now.
    pub(crate) fn start_looks(&mut self, scene: &Scene) {
        let new = Looks::from(scene);
        let now: Vec<_> = self.slow_things().collect();
        self.looks.ready = new.ready;
        if let Some(ready) = &mut self.looks.ready {
            ready.extend(self.look.iter().flat_map(Look::slow_to_start));
        }
        self.looks.things = new.things;
        self.looks.things.extend(now);
    }

    /// Notes what nobody said that would come.
    pub(crate) fn check_looks(&mut self) {
        let tick = self.tick;
        let is_late = |thing: &SlowThing| !self.looks.things.contains(thing);
        let things: Vec<_> = self.slow_things().filter(is_late).collect();
        for thing in things {
            self.looks.things.insert(thing);
            self.looks.late_things.entry(thing).or_insert(tick);
        }
        let Some(ready) = &self.looks.ready else { return };
        for effect in self.look.iter().flat_map(Look::slow_to_start) {
            if !ready.contains(effect) {
                self.looks.late.entry(effect).or_insert(tick);
            }
        }
    }
}
