use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use forja_core::{Game, Levels};
use forja_render::Art;
use forja_schema::{InputLog, Look, MAX_LEVELS, Scene};
use serde_json::Value;

use crate::art::load_art;
use crate::envelope::Envelope;
use crate::files::{read_text, scene_of};

/// Most bytes of all the levels of a game but the first: they are in memory during the whole game.
const MAX_BYTES: usize = 64 * 1024 * 1024;

/// The scene of a command and every level that it leads to, all of them checked.
pub(crate) struct LevelFiles {
    path: String,
    pub(crate) first: Scene,
    others: BTreeMap<String, Scene>,
}

impl LevelFiles {
    pub(crate) fn read<G: Game>(game: &G, path: &str) -> Result<Self, Envelope> {
        let first = scene_of(game, path, &read_text(path)?)?;
        let mut missing: BTreeSet<String> = first.levels.clone();
        let mut read = Self { path: path.to_string(), first, others: BTreeMap::new() };
        let mut bytes = 0_usize;
        while let Some(level) = missing.pop_first() {
            let file = read.path_of(Some(&level));
            let text = read_text(&file)?;
            bytes = bytes.saturating_add(text.len());
            if read.others.len() >= MAX_LEVELS || bytes > MAX_BYTES {
                let summary = format!(
                    "{path} leads to more than {MAX_LEVELS} levels, or to more than {MAX_BYTES} bytes of them"
                );
                return Err(Envelope::bad_input(summary, Value::Null));
            }
            let scene = scene_of(game, &file, &text)?;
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

    /// Every scene with its file, the first one before.
    pub(crate) fn scenes(&self) -> impl Iterator<Item = (String, &Scene)> {
        let others = self.others.iter();
        let others = others.map(|(level, scene)| (self.path_of(Some(level)), scene));
        std::iter::once((self.path.clone(), &self.first)).chain(others)
    }

    pub(crate) fn scene(&self, level: Option<&str>) -> &Scene {
        level.and_then(|level| self.others.get(level)).unwrap_or(&self.first)
    }

    /// Reads everything that a level draws and prepares it for the graphics card.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn prepare_art(&self, level: &str) -> Result<Art, Envelope> {
        let mut art = self.load_art_to_play(Some(level), None)?;
        art.prepare();
        Ok(art)
    }

    /// Reads everything that a level draws, which has `look` now.
    pub(crate) fn load_art(
        &self,
        level: Option<&str>,
        look: Option<&Look>,
    ) -> Result<Art, Envelope> {
        let mut art = load_art(&self.path_of(level), self.scene(level))?;
        art.looks.extend(look.cloned());
        Ok(art)
    }

    /// The same to play it, when nothing that comes later may stop the picture.
    pub(crate) fn load_art_to_play(
        &self,
        level: Option<&str>,
        look: Option<&Look>,
    ) -> Result<Art, Envelope> {
        let may_show = Some(self.scene(level).slow_things());
        Ok(Art { may_show, ..self.load_art(level, look)? })
    }

    /// The first level in which the inputs are too much work.
    pub(crate) fn check_work(&self, inputs: &InputLog) -> Option<forja_schema::Diagnostic> {
        self.scenes().find_map(|(file, scene)| {
            let mut found = inputs.check_work(scene)?;
            found.message = format!("{file}: {}", found.message);
            Some(found)
        })
    }

    /// The longest input log that is not too much work in any level.
    pub(crate) fn most_ticks(&self) -> u64 {
        self.scenes().map(|(_, scene)| InputLog::most_ticks(scene)).min().unwrap_or_default()
    }

    /// The file of a level, or of the first scene.
    pub(crate) fn path_of(&self, level: Option<&str>) -> String {
        match level {
            None => self.path.clone(),
            Some(level) => {
                Path::new(&self.path).with_file_name(format!("{level}.json")).display().to_string()
            }
        }
    }
}
