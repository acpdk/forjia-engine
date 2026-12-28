use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use forja_core::{Game, Levels};
use forja_render::Art;
use forja_schema::{InputLog, MAX_LEVELS, Scene, parse_region, parse_scene};
use serde_json::Value;

use crate::art::load_art;
use crate::envelope::Envelope;
use crate::files::{check_rules, read_text};

/// Most bytes of all the levels of a game but the first, and of the regions of all: they are in memory
/// during the whole game.
const MAX_BYTES: usize = 64 * 1024 * 1024;

/// The scene of a command and every level that it leads to, all of them checked.
pub(crate) struct LevelFiles {
    path: String,
    pub(crate) first: Scene,
    others: BTreeMap<String, Scene>,
}

impl LevelFiles {
    pub(crate) fn read<G: Game>(game: &G, path: &str) -> Result<Self, Envelope> {
        let mut bytes = 0_usize;
        let first = read_scene(game, path, &read_text(path)?, &mut bytes)?;
        let mut missing: BTreeSet<String> = first.levels.clone();
        let mut read = Self { path: path.to_string(), first, others: BTreeMap::new() };
        while let Some(level) = missing.pop_first() {
            let file = read.path_of(Some(&level));
            let text = read_text(&file)?;
            bytes = bytes.saturating_add(text.len());
            if read.others.len() >= MAX_LEVELS || bytes > MAX_BYTES {
                return Err(too_much(path));
            }
            let scene = read_scene(game, &file, &text, &mut bytes)?;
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

    /// Every file that was read: the scenes and their regions.
    pub(crate) fn files(&self) -> impl Iterator<Item = String> {
        self.scenes().flat_map(|(path, scene)| {
            let names = scene.region_files().into_iter();
            let regions: Vec<_> = names.map(|name| region_path(&path, &name)).collect();
            std::iter::once(path).chain(regions)
        })
    }

    /// Whether `id` is in some scene, or in one of the regions that its name says.
    pub(crate) fn has_entity(&self, id: &str) -> bool {
        self.scenes().any(|(_, scene)| {
            let in_region = || {
                let (cell, id) = id.split_once('.')?;
                let entities = scene.regions.as_ref()?.entities_of(cell.parse().ok()?);
                Some(entities.iter().any(|entity| entity.id == id))
            };
            scene.entities.iter().any(|entity| entity.id == id) || in_region().unwrap_or(false)
        })
    }

    /// Reads everything that a level draws.
    pub(crate) fn load_art(&self, level: Option<&str>) -> Result<Art, Envelope> {
        let scene = level.and_then(|level| self.others.get(level)).unwrap_or(&self.first);
        load_art(&self.path_of(level), scene)
    }

    /// The first level in which the inputs are too much work.
    pub(crate) fn check_work(&self, inputs: &InputLog) -> Option<forja_schema::Diagnostic> {
        self.scenes().find_map(|(file, scene)| {
            let mut found = inputs.check_work(scene)?;
            found.message = format!("{file}: {}", found.message);
            Some(found)
        })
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

/// The file of a region of the scene at `path`.
fn region_path(path: &str, name: &str) -> String {
    Path::new(path).with_file_name("regions").join(format!("{name}.json")).display().to_string()
}

/// The scene that `text`, read from `path`, says, with its regions. It adds their size to `bytes`.
fn read_scene<G: Game>(
    game: &G,
    path: &str,
    text: &str,
    bytes: &mut usize,
) -> Result<Scene, Envelope> {
    let mut scene = parse_scene(text).map_err(|found| Envelope::bad_file(path, &found))?;
    read_regions(path, &mut scene, bytes)?;
    check_rules(game, path, &scene)?;
    Ok(scene)
}

/// Reads the files of the regions of the scene at `path`, and adds their size to `bytes`.
fn read_regions(path: &str, scene: &mut Scene, bytes: &mut usize) -> Result<(), Envelope> {
    for name in scene.region_files() {
        let file = region_path(path, &name);
        let text = read_text(&file)?;
        *bytes = bytes.saturating_add(text.len());
        if *bytes > MAX_BYTES {
            return Err(too_much(path));
        }
        parse_region(&text, &name, scene).map_err(|found| Envelope::bad_file(&file, &found))?;
    }
    scene.check_crowds().map_or(Ok(()), |found| Err(Envelope::bad_file(path, &[found])))
}

fn too_much(path: &str) -> Envelope {
    let summary = format!(
        "{path} leads to more than {MAX_LEVELS} levels, or to more than {MAX_BYTES} bytes of levels \
         and regions"
    );
    Envelope::bad_input(summary, Value::Null)
}
