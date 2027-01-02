use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use forja_core::{Game, Levels};
use forja_render::Art;
use forja_schema::{InputLog, Look, MAX_LEVELS, Scene, parse_region};
use serde_json::Value;

use crate::art::load_art;
use crate::envelope::Envelope;
use crate::files::{read_text, scene_of};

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
        let first = scene_of(game, path, &read_text(path)?, &mut bytes)?;
        let mut missing: BTreeSet<String> = first.levels.clone();
        let mut read = Self { path: path.to_string(), first, others: BTreeMap::new() };
        while let Some(level) = missing.pop_first() {
            let file = read.path_of(Some(&level));
            let text = read_text(&file)?;
            bytes = bytes.saturating_add(text.len());
            if read.others.len() >= MAX_LEVELS || bytes > MAX_BYTES {
                return Err(too_much(path));
            }
            let scene = scene_of(game, &file, &text, &mut bytes)?;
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

/// The file of a region of the scene at `path`.
fn region_path(path: &str, name: &str) -> String {
    Path::new(path).with_file_name("regions").join(format!("{name}.json")).display().to_string()
}

/// Reads the files of the regions of the scene at `path`, and adds their size to `bytes`.
pub(crate) fn read_regions(
    path: &str,
    scene: &mut Scene,
    bytes: &mut usize,
) -> Result<(), Envelope> {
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

#[cfg(test)]
mod tests {
    use forja_core::{Input, Status, World};
    use forja_schema::Diagnostic;
    use serde_json::json;

    use super::*;
    use crate::commands::tests::{EMPTY_SCENE, answer};

    /// The camera goes 100 metres to the right in each tick.
    struct Rail;

    impl Game for Rail {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic> {
            let has_box = scene.all_entities().any(|(_, entity)| entity.id == "box");
            let missing = Diagnostic::new("no_box", "entities", "there is no box", "Add it.");
            if has_box { Vec::new() } else { vec![missing] }
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, _: &Input<Self>) {
            world.camera.position[0] += 100.0;
            world.camera.target[0] += 100.0;
            if let Some(box_) = world.bodies.get_mut("0_0.box") {
                box_.color = [0.0, 1.0, 0.0];
            }
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn a_large_map_is_checked_played_and_seen_by_its_regions() {
        let scene = EMPTY_SCENE.replace(
            "\"entities\"",
            r#""regions": {"side": 50, "distance": 60, "corner": [-25, -25],
                "legend": {"a": "red"}, "rows": ["a.........a"]}, "entities""#,
        );
        let region = |color: &str| {
            format!(
                r#"{{"format": 2, "entities": [{{"id": "box", "position": [0, 0, 0],
                    "size": [9, 9, 0.1], "color": {color}}}]}}"#
            )
        };
        let red = region("[1, 0, 0]");
        let files = [("regions/red.json", red.as_bytes())];
        let found = answer(&Rail, &scene, &files, &["check"]).json;
        let regions = json!({"columns": 11, "rows": 1, "files": {"red": 1},
            "most_entities_at_once": 1, "most_entities_around": "0_0"});
        let by_scene = found["data"]["regions"].as_object().unwrap();
        assert!(by_scene.keys().all(|file| file.ends_with(".json")), "{found}");
        assert_eq!(by_scene.values().collect::<Vec<_>>(), [&regions], "{found}");

        let ask = ["run", "--entity", "0_0.box", "--entity", "10_0.box"];
        let found = answer(&Rail, &scene, &files, &ask).json;
        assert_eq!(found["data"]["regions"], json!(["8_0", "9_0", "10_0"]), "{found}");
        assert_eq!(found["data"]["entities"]["0_0.box"]["color"], json!([0.0, 1.0, 0.0]));
        assert_eq!(found["data"]["entities"]["10_0.box"]["position"], json!([500.0, 0.0, 0.0]));
        let warnings = found["warnings"].as_array().unwrap();
        assert!(warnings.len() == 1 && warnings[0].as_str().unwrap().starts_with("`0_0.box`"));
        let unknown = answer(&Rail, &scene, &files, &["run", "--entity", "1_0.box"]).json;
        assert!(unknown["summary"].as_str().unwrap().contains("no entity `1_0.box`"));

        for (tick, seen) in [("0", [255, 0, 0]), ("3", [0, 0, 0]), ("5", [255, 0, 0])] {
            let options = ["capture", "--width", "16", "--height", "16", "--tick", tick];
            let picture = answer(&Rail, &scene, &files, &options).picture;
            let decoder = png::Decoder::new(std::io::Cursor::new(picture));
            let mut reader = decoder.read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            assert_eq!(rgba[(8 * 16 + 8) * 4..][1..3], seen[1..], "tick {tick}");
            assert_eq!(rgba[(8 * 16 + 8) * 4] > 100, seen[0] > 100, "tick {tick}");
        }

        let wrong = region("[1, 0, 300]");
        let found = answer(&Rail, &scene, &[("regions/red.json", wrong.as_bytes())], &["check"]);
        assert!(found.json["summary"].as_str().unwrap().contains("red.json"), "{}", found.json);
        let missing = answer(&Rail, &scene, &[], &["check"]).json;
        assert!(missing["summary"].as_str().unwrap().contains("red.json"), "{missing}");
    }
    /// Each player only has what is near.
    struct Apart;

    impl Game for Apart {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];
        const SIGHT: Option<f32> = Some(50.0);

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, _: &mut World<()>, _: &Input<Self>) {}
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn a_game_whose_players_are_far_from_each_other_has_no_regions() {
        let regions = r#""regions": {"side": 50, "distance": 60, "legend": {}, "rows": ["."]},"#;
        let scene = EMPTY_SCENE.replace("\"entities\"", &format!("{regions} \"entities\""));
        let found = answer(&Apart, &scene, &[], &["check"]).json;
        assert!(found.to_string().contains("regions_with_sight"), "{found}");
    }
}
