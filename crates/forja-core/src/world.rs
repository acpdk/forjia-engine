use std::collections::{BTreeMap, BTreeSet};

use forja_schema::{Camera, Scene};
use glam::Vec3;
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;
use serde::Serialize;

/// Most events a game keeps; later ones are only counted.
pub const MAX_EVENTS: usize = 10_000;

/// Everything that exists at one tick. `S` is the game's own state, such as the score.
#[derive(Clone, Debug, Serialize)]
pub struct World<S> {
    /// Ticks simulated so far.
    pub tick: u64,
    /// Every entity by id, always visited in the same order.
    pub bodies: BTreeMap<String, Body>,
    /// The game's own state.
    pub state: S,
    /// Point of view.
    pub camera: Camera,
    /// Colour behind everything.
    pub background: [f32; 3],
    random: Pcg32,
    #[serde(skip)]
    events: Vec<Event>,
    events_total: u64,
}

/// One entity during the game.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Body {
    /// Roles the game rules look for.
    pub tags: BTreeSet<String>,
    /// Centre, in metres.
    pub position: Vec3,
    /// Full width, height and depth, in metres.
    pub size: Vec3,
    /// Linear RGB from 0 to 1.
    pub color: [f32; 3],
}

/// Something the rules report, so that a reader knows why the state changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Event {
    /// When it happened.
    pub tick: u64,
    /// What happened, such as `coin_collected`.
    pub kind: &'static str,
    /// The entity it happened to.
    pub entity: String,
}

impl<S: Serialize> World<S> {
    pub(crate) fn new(scene: &Scene, state: S) -> Self {
        let bodies = scene.entities.iter().map(|entity| {
            let body = Body {
                tags: entity.tags.clone(),
                position: entity.position.into(),
                size: entity.size.into(),
                color: entity.color,
            };
            (entity.id.clone(), body)
        });
        Self {
            tick: 0,
            bodies: bodies.collect(),
            state,
            camera: scene.camera.clone(),
            background: scene.background,
            random: Pcg32::seed_from_u64(scene.seed),
            events: Vec::new(),
            events_total: 0,
        }
    }

    /// Ids of the entities with `tag`, in order.
    pub fn ids_with_tag(&self, tag: &str) -> Vec<String> {
        let tagged = self.bodies.iter().filter(|(_, body)| body.tags.contains(tag));
        tagged.map(|(id, _)| id.clone()).collect()
    }

    /// The next random number, the same for the same seed.
    pub fn random_u32(&mut self) -> u32 {
        self.random.next_u32()
    }

    /// Reports that something happened to `entity`.
    pub fn emit(&mut self, kind: &'static str, entity: &str) {
        self.events_total = self.events_total.saturating_add(1);
        if self.events.len() < MAX_EVENTS {
            self.events.push(Event { tick: self.tick, kind, entity: entity.to_string() });
        }
    }

    /// The first [`MAX_EVENTS`] events.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// How many events happened, kept or not.
    pub fn events_total(&self) -> u64 {
        self.events_total
    }

    /// Fingerprint of the whole world: equal worlds have equal hashes on every run.
    ///
    /// # Errors
    /// When the game's own state cannot be written as JSON.
    pub fn hash(&self) -> Result<u64, serde_json::Error> {
        serde_json::to_vec(self).map(|bytes| fnv1a(&bytes))
    }
}

impl Body {
    /// Whether the two boxes share space; touching sides do not count.
    pub fn overlaps(&self, other: &Self) -> bool {
        let distance = (self.position - other.position).abs() * 2.0;
        distance.cmplt(self.size + other.size).all()
    }
}

/// FNV-1a: the standard library's hasher may change between Rust versions.
fn fnv1a(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    bytes.iter().fold(OFFSET, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(PRIME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(x: f32) -> Body {
        Body {
            tags: BTreeSet::new(),
            position: Vec3::new(x, 0.0, 0.0),
            size: Vec3::ONE,
            color: [0.0; 3],
        }
    }

    #[test]
    fn touching_boxes_do_not_overlap() {
        assert!(body(0.0).overlaps(&body(0.99)));
        assert!(!body(0.0).overlaps(&body(1.0)));
    }

    #[test]
    fn hash_matches_the_published_fnv1a_values() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }
}
