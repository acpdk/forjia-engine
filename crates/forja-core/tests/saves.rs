//! A saved game goes on as the game it was.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use forja_core::{
    Game, Input, Replay, Simulation, SmokeHole, Status, Vec3, World, first_difference,
};
use forja_schema::{Breaks, Diagnostic, InputLog, Scene, parse_scene};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// What the rules of these tests remember.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
struct Memory {
    exact: f64,
    counts: BTreeMap<u32, Option<f32>>,
    touches: u32,
    #[serde(skip)]
    lost: u32,
}

/// Runs one rule every tick.
struct OneRule(Rule);

type Rule = fn(&mut World<Memory>);

impl Game for OneRule {
    type State = Memory;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[("jump", ())];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> Memory {
        Memory::default()
    }
    fn step(&self, world: &mut World<Memory>, input: &Input<Self>) {
        if input.is_held(()) {
            world.emit("jumped", "hero");
        }
        (self.0)(world);
    }
    fn status(&self, _: &World<Memory>) -> Status {
        Status::Playing
    }
}

/// Changes something of everything that a rule can change.
fn busy(world: &mut World<Memory>) {
    let tick = world.tick();
    let dice = f64::from(world.random_u32());
    world.state.exact = world.state.exact / 3.0 + dice / 7.0;
    world.state.counts.insert(tick as u32, tick.is_multiple_of(2).then_some(dice as f32 / 7.0));
    world.state.touches += world.began_touching().len() as u32;
    let hero = world.bodies.get_mut("hero").unwrap();
    hero.position.z += dice as f32 / 1e12;
    hero.set("health", dice / 3.0);
    hero.expression.insert("smile".to_string(), (dice / 1e10) as f32);
    let animation = hero.animation.as_mut().unwrap();
    animation.play(if tick % 20 < 10 { "walk" } else { "run" }, tick);
    if tick > 0 && tick.is_multiple_of(25) {
        let [from, to] = [hero.position, hero.position + Vec3::X];
        world.pierce_smoke(SmokeHole { from, to, radius: 0.4, seconds: 0.3 });
    }
    if tick == 30 {
        world.texts.get_mut("score").unwrap().text = "¡30!\n\"\\".to_string();
        let copy = world.bodies["hero"].clone();
        world.bodies.insert("copy".to_string(), copy);
        world.bodies.remove("crate");
        world.sun.color = [0.1, 0.2, 0.3];
        world.camera.position[0] = 0.1;
    }
}

fn scene(physics: bool) -> Scene {
    let thing = |id: &str, y: f32, motion: &str| {
        json!({"id": id, "tags": ["thing"], "position": [0.1, y, 0], "size": [1, 1, 1],
            "color": [0.3, 1, 1], "rotation": [0, 10, 0], "physics": {"motion": motion}})
    };
    let mut hero = thing("hero", 3.3, "dynamic");
    hero["model"] = json!("hero");
    hero["animation"] = json!({"name": "walk", "speed": 1.1});
    hero["emitter"] = json!({"effect": "smoke"});
    hero["lamp"] = json!({"color": [9, 4, 1], "reach": 8});
    hero["smoke"] = json!({"volume": 20, "life": 60});
    hero["values"] = json!({"locked": true, "key": "gold"});
    let floor = thing("floor", 0.0, "fixed");
    let lake = json!({"id": "lake", "position": [9, 0, 0], "size": [5, 1, 5], "color": [0, 1, 1],
        "water": {}});
    let scene = json!({"format": 2, "seed": 7, "physics": {"space": "3d"}, "background": [0, 0, 0],
        "camera": {"position": [0, 1, 9], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 60}},
        "models": {"hero": "hero.glb"}, "fonts": {"sans": "sans.ttf"},
        "effects": {"smoke": {"count": 5, "life": 1, "trail": true, "size": [0.1, 0.5],
            "color": [[1, 1, 1], [0, 0, 0]]}},
        "texts": {"score": {"text": "0", "font": "sans", "size": 0.1, "place": "top"}},
        "fog": {"color": [0.1, 0.1, 0.1], "visibility": 90}, "look": {"exposure": 1.3},
        "entities": [floor, lake, hero, thing("crate", 1.0, "dynamic")]});
    let mut scene = parse_scene(&scene.to_string()).unwrap_or_else(|found| panic!("{found:?}"));
    if !physics {
        scene.physics = None;
    }
    scene
}

fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, players: None, spans: Vec::new() }
}

/// The game after `ticks`, saved.
fn saved(game: &OneRule, scene: &Scene, ticks: u64) -> (String, u64) {
    let inputs = idle(ticks);
    let mut replay = Replay::new(game, scene, &inputs);
    replay.run_until(u64::MAX);
    (replay.world().save().unwrap(), replay.world().hash().unwrap())
}

#[test]
fn a_saved_game_is_the_same_to_the_last_bit() {
    for physics in [false, true] {
        let (game, scene) = (OneRule(busy), scene(physics));
        for ticks in [0, 1, 29, 45, 200] {
            let (save, hash) = saved(&game, &scene, ticks);
            let read = Simulation::resume(&game, &scene, &save).unwrap();
            assert_eq!(read.world().hash().unwrap(), hash, "{physics} {ticks}");
            assert_eq!(read.world().save().unwrap(), save);
        }
    }
}

#[test]
fn without_physics_a_saved_game_goes_on_as_if_it_had_not_stopped() {
    let (game, scene) = (OneRule(busy), scene(false));
    let (save, _) = saved(&game, &scene, 33);
    let long = idle(100);
    let mut whole = Replay::new(&game, &scene, &long);
    whole.run_until(u64::MAX);
    let rest = idle(67);
    let mut replay = Replay::of(Simulation::resume(&game, &scene, &save).unwrap(), &rest);
    replay.run_until(u64::MAX);
    let (world, whole) = (replay.world(), whole.world());
    assert_eq!((world.tick(), world.hash().unwrap()), (100, whole.hash().unwrap()));
    assert!(world.trail("hero").count() > 67, "what it left before is still seen");
    assert!(world.trail("hero").eq(whole.trail("hero")));
}

#[test]
fn the_ripples_of_a_saved_game_go_on() {
    fn swims(world: &mut World<Memory>) {
        let tick = world.tick();
        let hero = world.bodies.get_mut("hero").unwrap();
        hero.position = Vec3::new(7.0 + tick as f32 * 0.03, 0.4, 0.0);
        if tick == 5 {
            world.stir_water(Vec3::new(9.0, 0.5, 1.0), 0.1, 0.02);
            world.stir_water(Vec3::new(9.0, 0.5, 1.0), 0.1, f32::NAN);
        }
    }
    let (game, scene) = (OneRule(swims), scene(false));
    let (save, _) = saved(&game, &scene, 20);
    let (long, rest) = (idle(60), idle(40));
    let mut whole = Replay::new(&game, &scene, &long);
    let mut replay = Replay::of(Simulation::resume(&game, &scene, &save).unwrap(), &rest);
    whole.run_until(u64::MAX);
    replay.run_until(u64::MAX);
    assert!(whole.world().ripples().count() > 4);
    assert!(whole.world().ripples().eq(replay.world().ripples()));
}

#[test]
fn with_physics_a_saved_game_always_goes_on_the_same_way() {
    let (game, scene) = (OneRule(busy), scene(true));
    let (save, _) = saved(&game, &scene, 20);
    let rest = idle(300);
    let start = || {
        let simulation = Simulation::resume(&game, &scene, &save).unwrap();
        Ok::<_, forja_core::HashError>(Replay::of(simulation, &rest))
    };
    assert_eq!(first_difference(start).unwrap(), None);
}

#[test]
fn what_touched_before_saving_does_not_begin_to_touch_again() {
    let rule = |world: &mut World<Memory>| {
        world.state.touches += world.began_touching().len() as u32;
    };
    let (game, scene) = (OneRule(rule), scene(true));
    let whole = idle(400);
    let mut replay = Replay::new(&game, &scene, &whole);
    let mut began = 0;
    while replay.step() {
        // Saving in each tick in which something began to touch is the hardest case.
        if !replay.world().began_touching().is_empty() || replay.world().tick() == 390 {
            began += 1;
            let save = replay.world().save().unwrap();
            let next = idle(1);
            let mut other = Replay::of(Simulation::resume(&game, &scene, &save).unwrap(), &next);
            assert_eq!(other.world().began_touching(), replay.world().began_touching());
            for id in scene.entities.iter().map(|it| &it.id) {
                assert_eq!(other.world().touching(id), replay.world().touching(id), "{id}");
            }
            other.step();
            let expected = replay.world().state.touches as usize;
            let expected = expected + replay.world().began_touching().len();
            assert_eq!(other.world().state.touches as usize, expected);
            assert_eq!(other.world().began_touching(), [], "at {}", replay.world().tick());
        }
    }
    assert!(began > 1);
}

#[test]
fn the_inputs_of_a_saved_game_start_at_its_next_tick() {
    let (game, scene) = (OneRule(|_| {}), scene(false));
    let (save, _) = saved(&game, &scene, 50);
    let log = r#"{"format": 1, "ticks": 9, "spans": [{"from": 2, "to": 4, "actions": ["jump"]}]}"#;
    let inputs = forja_schema::parse_input_log(log, &forja_core::controls_of::<OneRule>()).unwrap();
    let mut replay = Replay::of(Simulation::resume(&game, &scene, &save).unwrap(), &inputs);
    replay.run_until(u64::MAX);
    let ticks: Vec<u64> = replay.world().events().map(|event| event.tick).collect();
    assert_eq!((replay.world().tick(), ticks), (59, vec![53, 54]));
}

#[test]
fn what_would_not_come_back_the_same_is_not_saved() {
    let cases: [(Rule, &str); 4] = [
        (|world| world.state.exact = f64::NAN, "world.state.exact"),
        (|world| world.bodies.get_mut("hero").unwrap().position.x = f32::INFINITY, "position"),
        (|world| world.state.counts = BTreeMap::from([(1, Some(f32::NAN))]), "not read back"),
        (|world| world.background[0] = f32::NAN, "world.background"),
    ];
    for (rule, reason) in cases {
        let (game, scene, inputs) = (OneRule(rule), scene(false), idle(1));
        let mut replay = Replay::new(&game, &scene, &inputs);
        replay.step();
        let error = replay.world().save().unwrap_err().to_string();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn a_damaged_save_is_refused_with_its_place_and_never_panics() {
    let (game, scene) = (OneRule(busy), scene(true));
    let (save, _) = saved(&game, &scene, 45);
    let resume = |text: &str| Simulation::resume(&game, &scene, text).map(|_| ());
    for (from, to, code, path) in [
        ("\"format\":2", "\"format\":1", "unknown_format", "format"),
        ("\"tick\":45", "\"tick\":-1", "bad_shape", "world.tick"),
        ("\"tick\":45", "\"tick\":18446744073709551615", "too_many_ticks", "world.tick"),
        ("\"place\":[", "\"place\":[9", "bad_shape", "world.smokes"),
        ("\"copy\":{", "\"hero\":{", "bad_shape", "world.bodies"),
        ("\"touches\"", "\"touched\"", "bad_shape", "world.state"),
    ] {
        let found = resume(&save.replacen(from, to, 1)).unwrap_err();
        assert!(found[0].code == code && found[0].path.starts_with(path), "{found:?}");
        assert!(found[0].fix.contains("Save the game again"));
    }
    never_panics_when_damaged(&save, resume);
}

/// Changes a letter of the text many times.
fn never_panics_when_damaged<T>(save: &str, resume: impl Fn(&str) -> T) {
    let mut random = 42_u64;
    let mut below = |limit: usize| {
        random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (random >> 33) as usize % limit
    };
    for _ in 0..2_000 {
        let mut bytes = save.as_bytes().to_vec();
        let at = below(bytes.len());
        bytes[at] = b"0123456789{}[]\",:-e"[below(19)];
        // A place too far for the physics says so, as when a rule writes it.
        let text = String::from_utf8_lossy(&bytes);
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| drop(resume(&text)))) {
            let text = panic.downcast_ref::<String>().unwrap();
            assert!(text.contains("the rules") || text.contains("a rule gave it"), "{text}");
        }
    }
}

#[test]
fn what_begins_to_touch_after_saving_is_noticed_once() {
    let rule = |world: &mut World<Memory>| {
        world.state.touches += world.began_touching().len() as u32;
    };
    let (game, scene) = (OneRule(rule), scene(true));
    let touches = |from: Simulation<OneRule>, ticks: u64| {
        let rest = idle(ticks);
        let mut replay = Replay::of(from, &rest);
        replay.run_until(u64::MAX);
        replay.world().state.touches
    };
    let whole = touches(Simulation::new(&game, &scene), 120);
    assert!(whole > 1);
    for tick in 0..100 {
        let (save, _) = saved(&game, &scene, tick);
        let read = Simulation::resume(&game, &scene, &save).unwrap();
        assert_eq!(touches(read, 120 - tick), whole, "saved at {tick}");
    }
}

#[test]
fn the_pieces_of_what_broke_are_saved() {
    let rule = |world: &mut World<Memory>| {
        if world.tick() == 5 {
            world.break_apart("crate", None);
        }
    };
    let mut scene = scene(true);
    let entity = scene.entities.iter_mut().find(|it| it.id == "crate").unwrap();
    entity.breaks = Some(Breaks { lasts: Some(9.0), ..Breaks::default() });
    let game = OneRule(rule);
    let (save, hash) = saved(&game, &scene, 30);
    let read = Simulation::resume(&game, &scene, &save).unwrap();
    assert!(read.world().bodies.values().filter(|it| it.piece.is_some()).count() > 5);
    assert_eq!(read.world().hash().unwrap(), hash);
    never_panics_when_damaged(&save, |text| Simulation::resume(&game, &scene, text).map(|_| ()));
}

#[test]
fn cloth_and_hair_go_on_as_they_were_and_damaged_ones_hang_again() {
    let entity = |id: &str, extra: serde_json::Value| {
        let mut entity = json!({"id": id, "position": [0, 5, 0], "size": [0.2, 0.2, 0.2],
            "color": [1, 1, 1]});
        entity.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        entity
    };
    let lock =
        json!({"root": [0, 1, 0], "points": [[0, 0.2, 0], [0.1, 0.2, 0]], "pinned_fraction": 0.5});
    let scene = json!({"format": 2, "seed": 7, "background": [0, 0, 0],
        "wind": {"direction": [1, 0, 0], "speed": 6},
        "camera": {"position": [0, 1, 9], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 60}},
        "entities": [entity("hero", json!({})),
            entity("cape", json!({"cloth": {}, "worn": {"by": "hero"}})),
            entity("wig", json!({"hair": {"length": 0.3, "guides": [lock]}, "worn": {"by": "hero"}}))]});
    let scene = parse_scene(&scene.to_string()).unwrap();
    let game = OneRule(|world| world.bodies.get_mut("hero").unwrap().position.x += 0.02);
    let (save, _) = saved(&game, &scene, 20);
    let (_, whole) = saved(&game, &scene, 40);
    let rest = idle(20);
    let mut replay = Replay::of(Simulation::resume(&game, &scene, &save).unwrap(), &rest);
    replay.run_until(u64::MAX);
    assert_eq!(replay.world().hash().unwrap(), whole);

    let mut damaged: serde_json::Value = serde_json::from_str(&save).unwrap();
    for id in ["cape", "wig"] {
        let threads = &mut damaged["world"]["soft"]["things"][id]["threads"];
        threads["points"].as_array_mut().unwrap().truncate(3);
    }
    let read = Simulation::resume(&game, &scene, &damaged.to_string()).unwrap();
    assert!(read.world().soft_thing("cape").is_none());
    let mut replay = Replay::of(read, &rest);
    replay.step();
    assert!(["cape", "wig"].iter().all(|id| replay.world().soft_thing(id).is_some()));
}

/// A level that the rules dig while things fall, jump and rest on it.
fn mine() -> Scene {
    let thing = |id: &str, x: f32, motion: &str| {
        json!({"id": id, "position": [x, 1.5, 0], "size": [0.8, 0.8, 1], "color": [1, 1, 1],
            "physics": {"motion": motion}})
    };
    let level = json!({"id": "level", "position": [0, 0, 0], "size": [8, 6, 1],
        "color": [1, 1, 1], "map": "m", "physics": {"motion": "fixed"}});
    let scene = json!({"format": 2, "seed": 7, "physics": {"space": "2d"}, "background": [0, 0, 0],
        "camera": {"position": [0, 1, 9], "target": [0, 0, 0],
            "projection": {"kind": "orthographic", "height": 9}},
        "sheets": {"s": {"image": "a.png", "cell": [8, 8], "animations": {"a": {"cells": [0]}}}},
        "maps": {"m": {"sheet": "s", "legend": {"#": "a", "=": "a"}, "platforms": "=",
            "rows": ["........", "........", ".######.", "........", "========", "########"]}},
        "entities": [level, thing("hero", -1.5, "character"), thing("crate", 1.5, "dynamic")]});
    parse_scene(&scene.to_string()).unwrap_or_else(|found| panic!("{found:?}"))
}

fn dig(world: &mut World<Memory>) {
    world.state.touches += world.began_touching().len() as u32;
    let dice = world.random_u32() as usize;
    if world.tick().is_multiple_of(5) {
        let tile = ['.', '#', '=', '.'][dice % 4];
        world.set_tile("level", dice / 4 % 8, 2 + dice / 32 % 3, tile);
    }
    for id in ["hero", "crate"] {
        if world.tick().is_multiple_of(60) && world.ground_under(id).is_some() {
            world.bodies.get_mut(id).unwrap().velocity.y = 7.0;
        }
    }
}

#[test]
fn the_tiles_that_the_rules_change_are_saved() {
    let (game, scene) = (OneRule(dig), mine());
    let flat = Scene { physics: None, ..scene.clone() };
    let (_, whole) = saved(&game, &flat, 400);
    for ticks in [0, 6, 150] {
        let (save, hash) = saved(&game, &scene, ticks);
        let read = Simulation::resume(&game, &scene, &save).unwrap();
        assert_eq!((read.world().hash().unwrap(), read.world().save().unwrap()), (hash, save));

        let (save, _) = saved(&game, &flat, ticks);
        let rest = idle(400 - ticks);
        let mut replay = Replay::of(Simulation::resume(&game, &flat, &save).unwrap(), &rest);
        replay.run_until(u64::MAX);
        assert_eq!(replay.world().hash().unwrap(), whole, "saved at {ticks}");
    }
    let (save, _) = saved(&game, &scene, 150);
    assert!(save.contains(r#""changed_tiles":{"map":"m","tiles":[["#));
    let rest = idle(600);
    let start = || {
        let simulation = Simulation::resume(&game, &scene, &save).unwrap();
        Ok::<_, forja_core::HashError>(Replay::of(simulation, &rest))
    };
    assert_eq!(first_difference(start).unwrap(), None);
    let whole = idle(900);
    let start = || Ok::<_, forja_core::HashError>(Replay::new(&game, &scene, &whole));
    assert_eq!(first_difference(start).unwrap(), None);
    never_panics_when_damaged(&save, |text| Simulation::resume(&game, &scene, text).map(|_| ()));
}

#[test]
fn a_game_that_goes_on_stands_on_the_tiles_it_had() {
    let bridge = |world: &mut World<Memory>| {
        if world.tick() == 0 {
            (1..7).for_each(|column| world.set_tile("level", column, 2, '.'));
            world.set_tile("level", 2, 2, '=');
            world.set_tile("level", 5, 2, '#');
        }
        world.state.touches += world.began_touching().len() as u32;
    };
    let (game, scene) = (OneRule(bridge), mine());
    let (save, _) = saved(&game, &scene, 200);
    let rest = idle(200);
    let mut replay = Replay::of(Simulation::resume(&game, &scene, &save).unwrap(), &rest);
    replay.run_until(u64::MAX);
    for id in ["hero", "crate"] {
        let feet = replay.world().bodies[id].position.y - 0.4;
        assert!((feet - 1.0).abs() < 0.01, "{id} {feet}");
    }
    assert_eq!(replay.world().state.touches, 2, "nothing begins to touch again");
}
