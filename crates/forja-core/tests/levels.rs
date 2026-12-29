//! The rules go from one level to another.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_core::{
    Body, Forms, Game, Input, LEVEL_ENTERED, Levels, Replay, Simulation, Status, Vec3, World,
    first_divergence,
};
use forja_schema::{Diagnostic, InputLog, Scene, Value, parse_scene};
use serde_json::json;

/// Goes to a level at some ticks, with the health of the hero.
struct Traveller(&'static [(u64, &'static str)]);

impl Game for Traveller {
    type State = u32;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> u32 {
        0
    }
    fn step(&self, world: &mut World<u32>, _: &Input<Self>) {
        world.state = world.state.wrapping_mul(3).wrapping_add(world.random_u32());
        let now = world.tick();
        for (_, level) in self.0.iter().filter(|(tick, _)| *tick == now) {
            world.bodies.get_mut("hero").unwrap().set("health", 7);
            world.enter(level);
        }
    }
    fn enter(&self, world: &mut World<u32>, scene: &Scene, before: &BTreeMap<String, Body>) {
        assert_eq!(world.bodies.len(), scene.entities.len());
        let health = before["hero"].number("health").unwrap();
        world.bodies.get_mut("hero").unwrap().set("health", health);
        world.emit("arrived", "hero");
    }
    fn status(&self, _: &World<u32>) -> Status {
        Status::Playing
    }
}

fn scene(x: f32, levels: &[&str]) -> Scene {
    let text = json!({"format": 1, "seed": 7, "background": [x / 10.0, 0, 0], "levels": levels,
        "camera": {"position": [0, 1, 9], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 60}},
        "wind": {"direction": [1, 0, 0], "speed": x, "gusts": 0},
        "physics": {"space": "3d"}, "effects": {"dust": {"count": 5, "life": 1, "trail": true, "size": [0.1, 0.1], "color": [[1, 1, 1], [1, 1, 1]]}},
        "entities": [
            {"id": "hero", "position": [x, 3, 0], "size": [1, 1, 1], "color": [1, 1, 1],
             "physics": {"motion": "dynamic"}, "emitter": {"effect": "dust", "start": 5},
             "smoke": {"volume": 5, "life": 1}},
            {"id": "flag", "position": [x, 5, 0], "size": [1, 1, 0.1], "color": [1, 1, 1], "cloth": {}},
            {"id": "floor", "position": [0, 0, 0], "size": [20, 1, 20], "color": [1, 1, 1],
             "physics": {"motion": "fixed"}}]});
    parse_scene(&text.to_string()).unwrap()
}

/// `start` goes to `cave`, `cave` to itself and `tower`, and `tower` nowhere.
fn scenes() -> (Scene, BTreeMap<String, Scene>) {
    let others = [("cave", scene(2.0, &["cave", "tower"])), ("tower", scene(3.0, &[]))];
    (scene(1.0, &["cave"]), others.map(|(name, scene)| (name.to_string(), scene)).into())
}

fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, spans: Vec::new() }
}

#[test]
fn a_level_starts_as_its_scene_says_and_the_state_goes_on() {
    let (first, others) = scenes();
    let levels = Levels { first: &first, others: &others, forms: &Forms::default() };
    let (game, still, inputs) = (Traveller(&[(99, "cave")]), Traveller(&[]), idle(400));
    let mut stayed = Replay::new(&still, levels, &inputs);
    let mut replay = Replay::new(&game, levels, &inputs);
    replay.run_until(99);
    assert_eq!(replay.world().level(), None);
    stayed.run_until(100);
    assert!(replay.step());

    let cloth = |world: &World<u32>| world.soft_thing("flag").unwrap().points.to_vec();
    let world = replay.world();
    assert_eq!((world.tick(), world.level()), (100, Some("cave")));
    assert_eq!(world.state, stayed.world().state, "nothing else changed it");
    assert_eq!(world.background, others["cave"].background);
    let hero = &world.bodies["hero"];
    assert_eq!((hero.position, hero.velocity), (Vec3::new(2.0, 3.0, 0.0), Vec3::ZERO));
    assert_eq!(hero.values["health"], Value::from(7), "`enter` brought it");
    let starts = (hero.emitter.as_ref().unwrap().start, hero.smoke.as_ref().unwrap().start);
    assert_eq!(starts, (105, 100), "counted from when it is entered");
    let new: Vec<_> = world.new_events().map(|it| (it.kind, it.entity.as_str())).collect();
    assert_eq!(new, [(LEVEL_ENTERED, "cave"), ("arrived", "hero")]);

    let trail: Vec<_> = world.trail("hero").map(|it| (it.tick, it.position.x)).collect();
    assert_eq!(trail, [(100, 2.0)], "its smoke does not come from the level left");
    assert!(cloth(world).iter().all(|point| point.x > 1.4), "it hangs where the new one is");

    // The second level, on its own, does the same with its physics, its smoke, its wind and its cloth.
    let mut alone = Replay::new(&still, &others["cave"], &inputs);
    replay.run_until(150);
    alone.run_until(50);
    let place = |world: &World<u32>| world.bodies["hero"].position;
    assert_eq!(place(replay.world()), place(alone.world()));
    assert_eq!(cloth(replay.world()), cloth(alone.world()));
    let point = place(alone.world());
    assert!(alone.world().smoke_at(point) > 0.0);
    assert_eq!(replay.world().smoke_at(point), alone.world().smoke_at(point));
}

#[test]
fn a_game_with_levels_repeats_and_goes_on_from_a_save_in_any_of_them() {
    let (first, others) = scenes();
    let levels = Levels { first: &first, others: &others, forms: &Forms::default() };
    let game = Traveller(&[(20, "cave"), (30, "cave"), (40, "tower")]);
    assert_eq!(first_divergence(&game, levels, &idle(200)).unwrap(), None);
    for (tick, level) in [(20, None), (21, Some("cave")), (35, Some("cave")), (45, Some("tower"))] {
        let inputs = idle(tick);
        let mut replay = Replay::new(&game, levels, &inputs);
        replay.run_until(u64::MAX);
        let save = replay.world().save().unwrap();
        let read = Simulation::resume(&game, levels, &save).unwrap();
        assert_eq!(read.world().level(), level);
        assert_eq!(read.world().hash().unwrap(), replay.world().hash().unwrap());
        let rest = idle(60);
        let mut rest = Replay::of(read, &rest);
        rest.run_until(u64::MAX);
        assert_eq!(rest.world().level(), Some("tower"));
        if level.is_some() {
            let found = Simulation::resume(&game, &first, &save).map(|_| ()).unwrap_err();
            assert_eq!((found[0].code, found[0].path.as_str()), ("unknown_level", "world.level"));
        }
    }
}

#[test]
#[should_panic(expected = "the level \"tower\", which is not in `levels`")]
fn rules_cannot_enter_a_level_that_the_scene_does_not_name() {
    let (first, others) = scenes();
    let (game, inputs) = (Traveller(&[(3, "tower")]), idle(9));
    let forms = Forms::default();
    let mut replay =
        Replay::new(&game, Levels { first: &first, others: &others, forms: &forms }, &inputs);
    replay.run_until(u64::MAX);
}

/// Comes back through the other door of a level: `enter` takes the hero away from the first one.
struct Doors;

impl Game for Doors {
    type State = Vec<(String, String)>;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> Self::State {
        Vec::new()
    }
    fn step(&self, world: &mut World<Self::State>, _: &Input<Self>) {
        if world.tick() == 0 {
            world.enter("house");
        }
        let began = world.began_touching().to_vec();
        world.state.extend(began);
    }
    fn enter(&self, world: &mut World<Self::State>, _: &Scene, _: &BTreeMap<String, Body>) {
        world.bodies.get_mut("hero").unwrap().position = Vec3::new(9.0, 0.0, 0.0);
    }
    fn status(&self, _: &World<Self::State>) -> Status {
        Status::Playing
    }
}

#[test]
fn what_enter_moves_touches_only_where_it_leaves_it() {
    let house = |levels: &[&str], x: f32| {
        let door = |id: &str, x: f32| {
            json!({"id": id, "position": [x, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1],
                "physics": {"motion": "fixed", "sensor": true}})
        };
        let mut hero = door("hero", x);
        hero["physics"] = json!({"motion": "kinematic"});
        let text = json!({"format": 1, "seed": 7, "background": [0, 0, 0], "levels": levels,
            "camera": {"position": [0, 1, 9], "target": [0, 0, 0],
                "projection": {"kind": "perspective", "fov_degrees": 60}},
            "physics": {"space": "3d"},
            "entities": [hero, door("house", 0.0), door("way_back", 9.0)]});
        parse_scene(&text.to_string()).unwrap()
    };
    let (first, others) = (house(&["house"], 5.0), [("house".to_string(), house(&[], 0.0))].into());
    let inputs = idle(9);
    let forms = Forms::default();
    let mut replay =
        Replay::new(&Doors, Levels { first: &first, others: &others, forms: &forms }, &inputs);
    replay.step();
    let entered = replay.world().new_events().next().unwrap().position;
    assert_eq!(entered, None, "it happened to the level, not to the entity with its name");
    assert_eq!(replay.world().touching("hero"), ["way_back"]);
    replay.run_until(u64::MAX);
    assert_eq!(replay.world().state, [("hero".to_string(), "way_back".to_string())]);
}
