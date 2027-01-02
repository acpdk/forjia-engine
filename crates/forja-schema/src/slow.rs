use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Entity, Lamp, Scene};

/// Something that the graphics card takes a while to prepare the first time that it is drawn.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SlowThing {
    /// `water` of an entity, and the rings on it.
    Water,
    /// `pool` of an entity.
    Pools,
    /// `smoke` of an entity.
    Smoke,
    /// `cloth` of an entity.
    Cloth,
    /// `hair` of an entity.
    Hair,
    /// `label` of an entity.
    Labels,
    /// `room` of an entity.
    Rooms,
    /// `lamp` of an entity.
    Lamps,
    /// A lamp with `shadows`.
    LampShadows,
    /// A lamp with `flat_shadows`.
    FlatShadows,
    /// `shadows` of `sun`.
    SunShadows,
    /// `fog` of the level.
    Fog,
}

impl SlowThing {
    /// Those of an entity: what is there of `things`, and its lamp.
    pub fn of<const N: usize>(
        things: [(Self, bool); N],
        lamp: Option<&Lamp>,
    ) -> impl Iterator<Item = Self> {
        Self::among(things).chain(lamp.into_iter().flat_map(Lamp::slow_things))
    }

    /// Those of `things` that are there.
    pub fn among<const N: usize>(things: [(Self, bool); N]) -> impl Iterator<Item = Self> + use<N> {
        things.into_iter().filter(|(_, is_there)| *is_there).map(|(thing, _)| thing)
    }

    /// Its name in a scene.
    pub fn name(self) -> &'static str {
        match self {
            Self::Water => "water",
            Self::Pools => "pools",
            Self::Smoke => "smoke",
            Self::Cloth => "cloth",
            Self::Hair => "hair",
            Self::Labels => "labels",
            Self::Rooms => "rooms",
            Self::Lamps => "lamps",
            Self::LampShadows => "lamp_shadows",
            Self::FlatShadows => "flat_shadows",
            Self::SunShadows => "sun_shadows",
            Self::Fog => "fog",
        }
    }
}

impl Lamp {
    fn slow_things(&self) -> impl Iterator<Item = SlowThing> + use<> {
        let things = [
            (SlowThing::Lamps, true),
            (SlowThing::LampShadows, self.shadows),
            (SlowThing::FlatShadows, self.flat_shadows),
        ];
        SlowThing::among(things)
    }
}

impl Entity {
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

impl Scene {
    /// What it shows when it starts, what its regions have and what it says in `may_show`.
    pub fn slow_things(&self) -> BTreeSet<SlowThing> {
        let sun = self.sun.as_ref().is_some_and(|sun| sun.shadows);
        let level = [(SlowThing::SunShadows, sun), (SlowThing::Fog, self.fog.is_some())];
        let regions = self.regions.iter().flat_map(crate::Regions::files).flat_map(|(_, it)| it);
        let entities = self.entities.iter().chain(regions).flat_map(Entity::slow_things);
        self.may_show.iter().copied().chain(SlowThing::among(level)).chain(entities).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slow_thing_has_the_name_that_a_scene_uses() {
        let schema = serde_json::to_value(schemars::schema_for!(SlowThing)).unwrap();
        let names = schema["oneOf"].as_array().unwrap().iter().map(|it| it["const"].clone());
        let mut count = 0;
        for name in names {
            let thing: SlowThing = serde_json::from_value(name.clone()).unwrap();
            assert_eq!(name, thing.name());
            count += 1;
        }
        assert_eq!(count, 12);
    }
}
