use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use forja_core::{Game, Levels};
use forja_render::Art;
use forja_schema::{InputLog, MAX_LEVELS, Scene};
use serde_json::Value;

use crate::art::load_art;
use crate::envelope::Envelope;
use crate::files::read_scene;

/// The scene of a command and every level that it leads to, all of them checked.
pub(crate) struct LevelFiles {
    path: String,
    pub(crate) first: Scene,
    others: BTreeMap<String, Scene>,
}

impl LevelFiles {
    pub(crate) fn read<G: Game>(game: &G, path: &str) -> Result<Self, Envelope> {
        let first = read_scene(game, path)?;
        let mut missing: BTreeSet<String> = first.levels.clone();
        let mut read = Self { path: path.to_string(), first, others: BTreeMap::new() };
        while let Some(level) = missing.pop_first() {
            if read.others.len() >= MAX_LEVELS {
                let summary = format!("{path} leads to more than {MAX_LEVELS} levels");
                return Err(Envelope::bad_input(summary, Value::Null));
            }
            let scene = read_scene(game, &read.path_of(Some(&level)))?;
            let new =
                scene.levels.iter().filter(|it| **it != level && !read.others.contains_key(*it));
            missing.extend(new.cloned());
            read.others.insert(level, scene);
        }
        Ok(read)
    }

    pub(crate) fn levels(&self) -> Levels<'_> {
        Levels { first: &self.first, others: &self.others }
    }

    /// The names of the levels, without the first scene.
    pub(crate) fn names(&self) -> impl Iterator<Item = &String> {
        self.others.keys()
    }

    /// Every scene, the first one before.
    pub(crate) fn scenes(&self) -> impl Iterator<Item = &Scene> {
        std::iter::once(&self.first).chain(self.others.values())
    }

    /// Reads everything that a level draws.
    pub(crate) fn load_art(&self, level: Option<&str>) -> Result<Art, Envelope> {
        let scene = level.and_then(|level| self.others.get(level)).unwrap_or(&self.first);
        load_art(&self.path_of(level), scene)
    }

    /// The first level in which the inputs are too much work.
    pub(crate) fn check_work(&self, inputs: &InputLog) -> Option<forja_schema::Diagnostic> {
        self.scenes().find_map(|scene| inputs.check_work(scene))
    }

    fn path_of(&self, level: Option<&str>) -> String {
        match level {
            None => self.path.clone(),
            Some(level) => {
                Path::new(&self.path).with_file_name(format!("{level}.json")).display().to_string()
            }
        }
    }
}
