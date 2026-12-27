use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io;

use forja_schema::{Camera, Scene};
use glam::Vec3;
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg32;
use serde::Serialize;

/// Most events a game keeps; the oldest are forgotten first.
pub const MAX_EVENTS: usize = 10_000;

/// Everything that exists at one tick. `S` is the game's own state, such as the score.
#[derive(Clone, Debug, Serialize)]
pub struct World<S> {
    tick: u64,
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
    events: VecDeque<Event>,
    events_total: u64,
    events_hash: u64,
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
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Event {
    /// The tick that shows its result: `capture` it to see what happened.
    pub tick: u64,
    /// What happened, such as `coin_collected`.
    pub kind: &'static str,
    /// The entity it happened to.
    pub entity: String,
    /// Where the entity was, in metres; nothing when it no longer existed.
    pub position: Option<Vec3>,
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
            events: VecDeque::new(),
            events_total: 0,
            events_hash: Fnv1a::default().0,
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

    /// Ticks simulated so far.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub(crate) fn advance(&mut self) {
        self.tick = self.tick.saturating_add(1);
    }

    /// Reports that something happened to `entity`. Report it before removing the entity, so that
    /// the event, and its sound, have a place.
    pub fn emit(&mut self, kind: &'static str, entity: &str) {
        let event = Event {
            tick: self.tick.saturating_add(1),
            kind,
            entity: entity.to_string(),
            position: self.bodies.get(entity).map(|body| body.position),
        };
        let mut hash = Fnv1a(self.events_hash);
        for bytes in [&event.tick.to_le_bytes()[..], kind.as_bytes(), &[0], entity.as_bytes(), &[0]]
        {
            hash.add(bytes);
        }
        self.events_hash = hash.0;
        self.events_total = self.events_total.saturating_add(1);
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    /// The last [`MAX_EVENTS`] events, oldest first.
    pub fn events(&self) -> impl ExactSizeIterator<Item = &Event> {
        self.events.iter()
    }

    /// The events of the last tick played.
    pub fn new_events(&self) -> impl Iterator<Item = &Event> {
        let older = self.events.partition_point(|event| event.tick < self.tick);
        self.events.range(older..)
    }

    /// How many events happened, kept or not.
    pub fn events_total(&self) -> u64 {
        self.events_total
    }

    /// Fingerprint of the whole world, past events included: equal worlds have equal hashes on
    /// every run. It reads the exact bits of each number, so NaN and infinity count as different.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn hash(&self) -> Result<u64, HashError> {
        postcard::to_io(self, Fnv1a::default()).map(|hash| hash.0).map_err(HashError)
    }
}

/// The game's own state cannot be serialized.
#[derive(Debug)]
pub struct HashError(postcard::Error);

impl std::fmt::Display for HashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the game's own state cannot be serialized: {}", self.0)
    }
}

impl std::error::Error for HashError {}

impl Body {
    /// Whether the two boxes share space; touching sides do not count.
    pub fn overlaps(&self, other: &Self) -> bool {
        let distance = (self.position - other.position).abs() * 2.0;
        distance.cmplt(self.size + other.size).all()
    }
}

/// FNV-1a: the standard library's hasher may change between Rust versions.
struct Fnv1a(u64);

impl Default for Fnv1a {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv1a {
    fn add(&mut self, bytes: &[u8]) {
        const PRIME: u64 = 0x0100_0000_01b3;
        self.0 = bytes.iter().fold(self.0, |hash, b| (hash ^ u64::from(*b)).wrapping_mul(PRIME));
    }
}

impl io::Write for Fnv1a {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.add(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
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
        let mut hash = Fnv1a::default();
        assert_eq!(hash.0, 0xcbf2_9ce4_8422_2325);
        hash.add(b"foobar");
        assert_eq!(hash.0, 0x8594_4171_f739_67e8);
    }

    #[test]
    fn an_event_keeps_the_place_of_its_entity_and_is_new_for_one_tick() {
        let scene = forja_schema::parse_scene(
            r#"{"format": 1, "seed": 1, "background": [0, 0, 0], "camera": {"position": [0, 1, 1],
            "target": [0, 0, 0], "projection": {"kind": "orthographic", "height": 1}}, "entities":
            [{"id": "coin", "position": [3, 0, 0], "size": [1, 1, 1], "color": [1, 1, 0]}]}"#,
        );
        let mut world = World::new(&scene.unwrap(), ());
        world.emit("found", "coin");
        world.bodies.remove("coin");
        world.emit("gone", "coin");
        world.advance();
        let new = |world: &World<()>| -> Vec<_> {
            world.new_events().map(|event| (event.kind, event.position)).collect()
        };
        assert_eq!(new(&world), [("found", Some(Vec3::new(3.0, 0.0, 0.0))), ("gone", None)]);
        world.advance();
        assert_eq!(new(&world), []);
    }
}
