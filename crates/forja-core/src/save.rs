use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::sync::Arc;

use forja_physics::Physics;
use forja_schema::{Diagnostic, MAX_FILE_BYTES, SCENE_FORMAT, parse_save};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::levels::unknown_level;
use crate::puppets::Puppets;
use crate::ripples::Ripples;
use crate::trails::Trails;
use crate::world::{gravity_of, solids_of};
use crate::{Levels, Past, World};

/// Far more than any game lasts, and far from where the count of ticks would stop.
const MAX_SAVED_TICK: u64 = 1 << 53;

/// What a saved game holds, to write it.
#[derive(Serialize)]
struct Written<'a, S> {
    format: u32,
    began_touching: &'a [(String, String)],
    touching: BTreeSet<(String, String)>,
    world: &'a World<S>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    trails: &'a BTreeMap<String, VecDeque<Past>>,
    #[serde(skip_serializing_if = "Ripples::is_empty")]
    ripples: &'a Ripples,
}

/// What a saved game holds, once read.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read<S> {
    format: u32,
    began_touching: Vec<(String, String)>,
    touching: BTreeSet<(String, String)>,
    #[serde(default)]
    trails: BTreeMap<String, VecDeque<Past>>,
    #[serde(default)]
    ripples: Ripples,
    world: World<S>,
}

impl<S: Serialize + DeserializeOwned> World<S> {
    /// The whole game as JSON, to go on from it with [`Simulation::resume`](crate::Simulation::resume).
    /// The last events are not in it.
    ///
    /// # Errors
    /// When it would not come back the same: the game's own state has something that JSON or its
    /// `Deserialize` loses, a number is not finite, or it is too large to be read again.
    pub fn save(&self) -> Result<String, SaveError> {
        let written = Written {
            format: SCENE_FORMAT,
            began_touching: self.began_touching(),
            touching: self.physics.as_ref().map(Physics::touching_pairs).unwrap_or_default(),
            trails: &self.trails.of,
            ripples: &self.ripples,
            world: self,
        };
        let text = serde_json::to_string(&written).map_err(|error| SaveError(error.to_string()))?;
        if text.len() as u64 > MAX_FILE_BYTES {
            let size = text.len();
            return Err(SaveError(format!("it takes {size} bytes; the limit is {MAX_FILE_BYTES}")));
        }
        let read: Read<S> = parse_save(&text).map_err(|found| SaveError(first_of(&found)))?;
        let hash = |world: &Self| world.hash().map_err(|error| SaveError(error.to_string()));
        if hash(&read.world)? != hash(self)? {
            let lost = "something in the state of the game is not read back as it was written";
            return Err(SaveError(lost.to_string()));
        }
        Ok(text)
    }

    /// The game that [`World::save`] wrote, in the `levels` it was played in.
    pub(crate) fn resume(text: &str, levels: &Levels) -> Result<Self, Vec<Diagnostic>> {
        let Read { format, began_touching, touching, trails, ripples, mut world } =
            parse_save(text)?;
        if format != SCENE_FORMAT {
            return Err(vec![Diagnostic::new(
                "unknown_format",
                "format",
                format!("format {format} is not supported"),
                "Save the game again with this version of the engine.",
            )]);
        }
        if world.ticks_played() > MAX_SAVED_TICK {
            return Err(vec![Diagnostic::new(
                "too_many_ticks",
                "world.tick",
                format!("tick {}, the limit is {MAX_SAVED_TICK}", world.ticks_played()),
                "Save the game again: the file is damaged.",
            )]);
        }
        let level = world.level();
        let scene = levels.scene_of(level);
        let scene = scene.ok_or_else(|| vec![unknown_level(level.unwrap_or_default())])?;
        world.trails = Trails::resume(scene, trails, (world.tick(), &world.bodies));
        world.puppets = Puppets::from(scene);
        world.ripples = ripples.resume(world.tick());
        world.looks.start(scene, world.look.as_ref());
        world.soft.resume(gravity_of(scene));
        world.pools.resume(scene);
        world.maps = Arc::new(scene.maps.clone());
        world.lands = Arc::new(scene.lands.clone());
        world.copies = Arc::new(scene.copies.clone());
        let (maps, lands) = (&world.maps, &world.lands);
        world.physics = scene.physics.as_ref().map(|settings| {
            // Finding what touches may change the last bit of a place, which is already right.
            let mut bodies = world.bodies.clone();
            let solids = &mut solids_of(lands, &mut bodies);
            Physics::resume(settings, maps.clone(), solids, began_touching, touching)
        });
        Ok(world)
    }
}

impl SaveError {
    pub(crate) fn of(found: &[Diagnostic]) -> Self {
        Self(first_of(found))
    }
}

fn first_of(found: &[Diagnostic]) -> String {
    let first = found.first().map(|it| format!("{}: {}", it.path, it.message));
    first.unwrap_or_default()
}

/// Why a game cannot be saved.
#[derive(Debug)]
pub struct SaveError(String);

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the game cannot be saved: {}", self.0)
    }
}

impl std::error::Error for SaveError {}
