use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::Args;
use forja_core::{Game, Replay, Simulation};
use forja_judge::Judge;
use forja_render::{Art, Frame, PlacedLamp, PreparedKind, PreparedThing};
use forja_schema::Camera;
use glam::Vec3;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::{check_output_path, read_inputs, write_bytes};
use crate::levels::LevelFiles;
use crate::report::{level_frame_of, number_of};

/// The camera is looked at once in each second of a play, and what moves these many times.
const LOOKS_IN_A_SECOND: u32 = 4;
/// Most directions of the sun, and how far from each other they are, as the cosine of the angle.
const MOST_SUNS: usize = 8;
const SAME_SUN: f32 = 0.9986;
/// What moves less than this, in metres and in parts of its rotation, is still.
const STILL: f32 = 0.01;
/// Most things that open: each one takes twice as long again as the rest of the level.
const MOST_OPEN: usize = 8;

#[derive(Args)]
pub(crate) struct PrepareLightOptions {
    scene: String,
    /// Logs of whole plays, best of players that go to every place that can be reached
    #[arg(long, num_args = 1.., required = true)]
    inputs: Vec<String>,
    /// Entities that open and close in the plays, such as doors: the light goes with them. Each one takes
    /// twice as long again
    #[arg(long, num_args = 1..=MOST_OPEN)]
    opens: Vec<String>,
}

/// What some plays saw.
#[derive(Default)]
struct Plays {
    /// The first picture, whose things the others are compared with.
    first: Option<Frame>,
    moved: BTreeSet<u64>,
    /// The places that each of the things that open had.
    opens: BTreeMap<u64, Vec<PreparedThing>>,
    cameras: Vec<Camera>,
    suns: Vec<Vec3>,
    /// The brightest colour of each lamp and of the sun, to know what matters.
    lamps: BTreeMap<u64, PlacedLamp>,
    sun: Vec3,
}

/// Plays every log and computes the light that arrives from all sides at what does not move, for the file
/// that the scene names in `look.prepared_light`.
pub(crate) fn prepare_light<G: Game>(
    game: &G,
    options: &PrepareLightOptions,
) -> Result<Envelope, Envelope> {
    let mut levels = LevelFiles::read(game, &options.scene)?;
    // The file may not be there yet.
    let look = levels.first.look.as_mut().and_then(|look| look.prepared_light.take());
    let Some(file) = look else {
        let summary = format!("{}: its `look` has no `prepared_light`", options.scene);
        let next =
            "Write there the name of the file to make, as \"level.light\", and `bounced_light`.";
        return Err(Envelope::bad_input(summary, Value::Null).with_next(next));
    };
    let out = Path::new(&options.scene).with_file_name(&file);
    check_output_path(&out, "light")?;
    let logs: Vec<_> =
        options.inputs.iter().map(|path| read_inputs::<G>(path)).collect::<Result<_, _>>()?;
    let opens = options.opens.iter().map(|it| (number_of(it), Vec::new())).collect();
    let mut plays = Plays { opens, ..Plays::default() };
    let ticks = u64::from(G::TICKS_PER_SECOND.div_ceil(LOOKS_IN_A_SECOND));
    for inputs in &logs {
        let mut replay = Replay::of(Simulation::new(game, levels.levels()), inputs);
        let mut turn = 0_u32;
        // Another level has its own light, so it is prepared alone.
        while replay.world().level().is_none() {
            plays.look(level_frame_of::<G>(replay.world()), turn.is_multiple_of(LOOKS_IN_A_SECOND));
            turn = turn.saturating_add(1);
            let next = replay.world().ticks_played().saturating_add(ticks);
            replay.run_until(next);
            if replay.world().ticks_played() < next {
                break;
            }
        }
    }
    let art = levels.load_art(None, None)?;
    let still = options.opens.iter().filter(|it| plays.poses(number_of(it)).is_empty());
    let still: Vec<&String> = still.collect();
    if !still.is_empty() {
        let summary = "some things of --opens do not move in the plays";
        let next = "Give a log of a play that opens them, or leave them out.";
        return Err(Envelope::bad_input(summary, json!({ "still": still })).with_next(next));
    }
    let poses: Vec<PreparedThing> = plays.opens.keys().flat_map(|it| plays.poses(*it)).collect();
    plays.moved.retain(|it| !plays.opens.contains_key(it));
    let moved = plays.moved.clone();
    let (cameras, suns) = (plays.cameras.clone(), plays.suns());
    let Some(frame) = plays.still(&art) else {
        let summary = "the plays are empty, so the camera saw nothing";
        return Err(Envelope::check_failed(summary, Value::Null));
    };
    let frames: Vec<(PreparedThing, Frame)> =
        poses.into_iter().map(|it| (it, with_pose(&frame, &it))).collect();
    let others: Vec<(PreparedThing, Judge<'_>)> =
        frames.iter().map(|(pose, frame)| (*pose, Judge::of_art(frame, &art))).collect();
    let light = Judge::of_art(&frame, &art).prepare(&cameras, &suns, &others);
    let bytes = light.to_bytes();
    write_bytes(&out, &bytes)?;
    let names = levels.first.entities.iter().map(|it| &it.id);
    let moved: Vec<&String> = names.filter(|it| moved.contains(&number_of(it))).collect();
    let is_lamp = |kind: &PreparedKind| matches!(kind, PreparedKind::Lamp(..));
    let data = json!({
        "file": out.display().to_string(), "bytes": bytes.len(),
        "cubes": light.cubes.len(), "places": light.places,
        "metres_between_places": light.coarsest,
        "suns": suns.len(),
        "lamps": light.sources.iter().filter(|it| is_lamp(&it.kind)).count(),
        "places_of_what_opens": light.poses.len(),
        "left_out_because_they_move": moved,
        "left_out": Judge::leaves_out(&frame, &art),
    });
    let summary = format!("The light of {} still things is ready", light.things.len());
    Ok(Envelope::success(summary, data)
        .with_next("Do it again when what does not move changes. `judge` says how right it is."))
}

impl Plays {
    fn look(&mut self, frame: Frame, is_for_camera: bool) {
        if is_for_camera {
            self.cameras.push(frame.camera.clone());
        }
        let sun = Vec3::from(frame.sun.direction).normalize_or(Vec3::Y);
        if frame.sun.color != [0.0; 3] && self.suns.iter().all(|it| it.dot(sun) < SAME_SUN) {
            self.suns.push(sun);
        }
        self.sun = self.sun.max(frame.sun.color.into());
        for lamp in &frame.lamps {
            let known = self.lamps.entry(lamp.item.id).or_insert_with(|| lamp.clone());
            let color = Vec3::from(known.lamp.color).max(lamp.lamp.color.into());
            known.lamp.color = color.into();
            let moved = Vec3::from(known.item.position).distance(lamp.item.position.into());
            if moved > STILL {
                self.moved.insert(lamp.item.id);
            }
        }
        // What an animation moves has no light that lasts.
        let groups = frame.groups.iter().map(|it| &it.model);
        let animated = frame.models.iter().chain(groups).filter(|it| it.animation.is_some());
        self.moved.extend(animated.map(|it| it.item.id));
        // Nor has cloth, which the wind moves, or what broke.
        self.moved.extend(frame.cloths.iter().map(|it| it.item.id));
        self.moved.extend(frame.pieces.iter().map(|it| it.item.id));
        let things = Judge::things(&frame);
        for thing in &things {
            if let Some(places) = self.opens.get_mut(&thing.id)
                && places.last().is_none_or(|it| !is_still(it, thing))
            {
                places.push(*thing);
            }
        }
        let Some(first) = &self.first else {
            self.first = Some(frame);
            return;
        };
        let first = Judge::things(first);
        let mut left = by_id(&first);
        for thing in &things {
            match left.remove(&thing.id) {
                Some(known) if is_still(known, thing) => {}
                _ => drop(self.moved.insert(thing.id)),
            }
        }
        // What is gone.
        self.moved.extend(left.keys());
    }

    /// The places of something that opens with which its light is computed, besides the first one: the
    /// farthest from that, and the one that is most in the middle.
    fn poses(&self, id: u64) -> Vec<PreparedThing> {
        let Some([first, rest @ ..]) = self.opens.get(&id).map(Vec::as_slice) else {
            return Vec::new();
        };
        let far = |it: &PreparedThing| first.far_from(it.position, it.rotation);
        let Some(last) = rest.iter().max_by(|a, b| far(a).total_cmp(&far(b))) else {
            return Vec::new();
        };
        if far(last) < STILL {
            return Vec::new();
        }
        let off = |it: &PreparedThing| (far(it) - last.far_from(it.position, it.rotation)).abs();
        let middle = rest.iter().min_by(|a, b| off(a).total_cmp(&off(b)));
        // One almost at an end would say nothing new.
        let middle = middle.filter(|it| off(it) < far(last) * 0.5);
        middle.into_iter().chain([last]).copied().collect()
    }

    /// The directions of the sun, spread evenly when it passes through too many.
    fn suns(&self) -> Vec<[f32; 3]> {
        let step = self.suns.len().div_ceil(MOST_SUNS).max(1);
        self.suns.iter().step_by(step).map(|it| it.to_array()).collect()
    }

    /// The first picture with only what never moves, and each lamp as bright as it was.
    fn still(self, art: &Art) -> Option<Frame> {
        let mut frame = Judge::seen_part(&self.first?, art);
        let is_still = |id: u64| !self.moved.contains(&id);
        frame.items.retain(|it| is_still(it.id));
        frame.coats.retain(|it| is_still(it.item.id));
        frame.cloths.clear();
        frame.pieces.clear();
        frame.models.retain(|it| is_still(it.item.id));
        frame.groups.retain(|it| is_still(it.model.item.id));
        frame.lamps = self.lamps.into_values().filter(|it| is_still(it.item.id)).collect();
        frame.sun.color = self.sun.into();
        Some(frame)
    }
}

/// The same with one of its things elsewhere.
fn with_pose(frame: &Frame, pose: &PreparedThing) -> Frame {
    let mut frame = frame.clone();
    let models = frame.models.iter_mut().map(|it| &mut it.item);
    let coats = frame.coats.iter_mut().map(|it| &mut it.item);
    for item in frame.items.iter_mut().chain(models).chain(coats).filter(|it| it.id == pose.id) {
        (item.position, item.rotation) = (pose.position, pose.rotation);
    }
    frame
}

fn by_id(things: &[PreparedThing]) -> BTreeMap<u64, &PreparedThing> {
    things.iter().map(|it| (it.id, it)).collect()
}

fn is_still(a: &PreparedThing, b: &PreparedThing) -> bool {
    let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < STILL);
    near(&a.position, &b.position) && near(&a.rotation, &b.rotation) && near(&a.size, &b.size)
}

/// Why the light of a file is no longer the one of the level that starts with `frame`.
pub(crate) fn outdated(art: &Art, frame: &Frame) -> Option<String> {
    let file = frame.look.as_ref()?.prepared_light.as_ref()?;
    let light = art.prepared_light.get(file)?;
    let things = Judge::things(frame);
    let now = by_id(&things);
    let changed =
        light.things.iter().filter(|it| now.get(&it.id).is_none_or(|now| !is_still(it, now)));
    let changed = changed.count();
    (changed > 0).then(|| {
        format!(
            "{changed} things of `{file}` are not where they were when its light was computed; run \
             `prepare-light` again"
        )
    })
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, reason = "it writes the files that the command reads")]
mod tests {
    use clap::Parser;
    use forja_core::{Input, Status, World};
    use forja_schema::{Diagnostic, Scene};

    use super::*;
    use crate::commands::Cli;

    /// Where `lift` goes up.
    struct Lift;

    impl Game for Lift {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, _: &Input<Self>) {
            if let Some(lift) = world.bodies.get_mut("lift") {
                lift.position.y += 0.01;
            }
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn prepare_light_leaves_out_what_moves_and_check_says_when_it_is_old() {
        let folder = std::env::temp_dir().join(format!("forja-prepare-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = |file: &str| folder.join(file).to_str().unwrap().to_string();
        let east = std::cell::Cell::new(0.0_f32);
        let write = |wall: f32, light: &str| {
            let x = east.get();
            let thing = |id: &str, [right, y, z]: [f32; 3], size: [f32; 3]| {
                let position = [x + right, y, z];
                json!({"id": id, "position": position, "size": size, "color": [0.5, 0.5, 0.5]})
            };
            let scene = json!({
                "format": 2, "seed": 1, "background": [0, 0, 0],
                "camera": {"position": [x, 1.5, 3], "target": [x, 0.5, 0],
                    "projection": {"kind": "perspective", "fov_degrees": 60}},
                "sun": {"direction": [1, 2, 1], "color": [1, 1, 1], "ambient": [0.2, 0.2, 0.2]},
                "look": {"bounced_light": true, "prepared_light": light},
                "entities": [
                    thing("floor", [0.0, -0.5, 0.0], [6.0, 1.0, 6.0]),
                    thing("wall", [0.0, 1.0, wall], [4.0, 2.0, 0.2]),
                    thing("lift", [1.0, 0.5, 0.0], [0.5, 0.5, 0.5]),
                    {"id": "flag", "position": [x, 1.5, 0], "size": [1, 1, 0.01], "color": [1, 0, 0], "cloth": {"held": "left"}},
                ],
            });
            std::fs::write(path("scene.json"), scene.to_string()).unwrap();
        };
        std::fs::write(path("play.json"), r#"{"format": 1, "ticks": 90, "spans": []}"#).unwrap();
        let run_with = |command: &str, more: &[&str]| {
            let arguments = ["game", command, &path("scene.json"), "--inputs", &path("play.json")];
            let arguments = arguments.iter().chain(more);
            let answer = Cli::try_parse_from(arguments).unwrap().execute(&Lift).to_json();
            serde_json::from_str::<Value>(&answer).unwrap()
        };
        let run = |command: &str| run_with(command, &[]);
        write(-1.0, "a.light");
        let missing = run("check");
        let made = run("prepare-light");
        let fresh = run("check");
        write(-1.5, "a.light");
        let old = run("check");
        let kept = std::fs::read(path("a.light")).unwrap();
        std::fs::write(path("a.light"), &kept[..kept.len() / 2]).unwrap();
        let damaged = run("check");
        write(-1.0, "a.png");
        let other = run("check");
        write(-1.0, "a.light");
        let still = run_with("prepare-light", &["--opens", "lift", "wall"]);
        let opens = run_with("prepare-light", &["--opens", "lift"]);
        let of_opens = run("check");
        east.set(20_000.0);
        write(-1.0, "a.light");
        let far = (run("prepare-light"), run("check"));
        std::fs::remove_dir_all(&folder).unwrap();

        assert_eq!(far.0["ok"], json!(true), "{far:?}");
        assert_eq!((&far.1["ok"], &far.1["warnings"]), (&json!(true), &json!([])), "far away");
        assert_eq!(still["ok"], json!(false), "{still}");
        assert!(still.to_string().contains(r#""still":["wall"]"#), "{still}");
        assert_eq!(opens["data"]["left_out_because_they_move"], json!(["flag"]), "{opens}");
        assert_eq!(opens["data"]["places_of_what_opens"], json!(2), "{opens}");
        assert_eq!((&of_opens["ok"], &of_opens["warnings"]), (&json!(true), &json!([])));
        assert!(missing.to_string().contains("Run `prepare-light`"), "{missing}");
        assert_eq!(made["data"]["left_out_because_they_move"], json!(["lift", "flag"]), "{made}");
        assert!(made["data"]["cubes"].as_u64() > Some(0), "{made}");
        assert_eq!((&fresh["ok"], &fresh["warnings"]), (&json!(true), &json!([])));
        assert!(old["warnings"].to_string().contains("1 things of `a.light`"), "{old}");
        assert!(damaged.to_string().contains("is damaged"), "{damaged}");
        assert!(other.to_string().contains("ends in `.light`"), "{other}");
    }
}
