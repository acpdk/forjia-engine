//! The example files play the same on every computer and in both build profiles.
#![allow(clippy::unwrap_used)]

use forja_core::{Game, Replay, Status, controls_of, first_divergence};
use forja_schema::{
    Forces, InputLog, InputSpan, Scene, parse_bindings, parse_input_log, parse_scene,
};
use minimal::Collector;

const ARENA: &str = include_str!("../scenes/arena.json");
const WIN: &str = include_str!("../inputs/win.json");
const WIN_TICKS: u64 = 343;
/// Changes only when the rules, the example files or the simulation change.
const WIN_HASH: u64 = 0x0522_376d_8f16_ac8d;

fn arena() -> Scene {
    parse_scene(ARENA).unwrap()
}

fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, spans: Vec::new() }
}

#[test]
fn the_example_inputs_win_with_the_recorded_result() {
    let inputs = parse_input_log(WIN, &controls_of::<Collector>()).unwrap();
    let arena = arena();
    let mut simulation = Replay::new(&Collector, &arena, &inputs);
    simulation.run_until(u64::MAX);
    assert_eq!(simulation.status(), Status::Won);
    assert_eq!(simulation.world().tick(), WIN_TICKS);
    assert_eq!(simulation.world().hash().unwrap(), WIN_HASH);
}

#[test]
fn both_plays_are_identical() {
    let inputs = parse_input_log(WIN, &controls_of::<Collector>()).unwrap();
    assert_eq!(first_divergence(&Collector, &arena(), &inputs).unwrap(), None);
}

#[test]
fn touching_the_guard_loses() {
    let mut scene = arena();
    let guard = scene.entities.iter().find(|entity| entity.id == "guard").unwrap().position;
    scene.entities.iter_mut().find(|entity| entity.id == "player").unwrap().position = guard;
    let inputs = idle(10);
    let mut simulation = Replay::new(&Collector, &scene, &inputs);
    simulation.run_until(u64::MAX);
    assert_eq!(simulation.status(), Status::Lost);
    assert_eq!(simulation.world().tick(), 1);
}

#[test]
fn nobody_leaves_the_arena() {
    let inputs = idle(20_000);
    let arena = arena();
    let mut simulation = Replay::new(&Collector, &arena, &inputs);
    while simulation.step() {
        let position = simulation.world().bodies["guard"].position;
        assert!(position.x.abs() <= 5.0 && position.z.abs() <= 5.0, "{position}");
    }
}

#[test]
fn asks_for_what_the_scene_is_missing() {
    let mut scene = arena();
    scene.entities.clear();
    let codes =
        |scene| -> Vec<_> { Collector.check_scene(scene).iter().map(|found| found.code).collect() };
    assert_eq!(codes(&scene), ["missing_entity", "missing_entity", "missing_coin"]);

    let mut scene = arena();
    scene.entities.iter_mut().for_each(|entity| entity.tags = ["coin".to_string()].into());
    assert_eq!(codes(&scene), ["not_a_coin", "not_a_coin"]);
}

#[test]
fn a_stick_walks_as_fast_as_the_keys_and_half_a_stick_half_as_fast() {
    let walked = |actions: &[&str], x: f32| {
        let mut inputs = idle(60);
        let actions = actions.iter().map(ToString::to_string).collect();
        inputs.spans = vec![InputSpan {
            from: 0,
            to: 60,
            actions,
            axes: [("x".into(), x)].into(),
            menu_entry: None,
        }];
        let arena = arena();
        let mut replay = Replay::new(&Collector, &arena, &inputs);
        let start = replay.world().bodies["player"].position.x;
        replay.run_until(u64::MAX);
        replay.world().bodies["player"].position.x - start
    };
    let keys = walked(&["right"], 0.0);
    assert!(keys > 0.0);
    assert_eq!(keys, walked(&[], 1.0));
    assert_eq!(keys, walked(&["right"], 1.0));
    assert!((walked(&[], 0.5) * 2.0 - keys).abs() < 0.01);
}

#[test]
fn the_example_bindings_are_valid() {
    let text = include_str!("../bindings.json");
    assert_eq!(parse_bindings(text, &controls_of::<Collector>()).err(), None);
}

#[test]
fn the_gamepad_shakes_near_the_guard_and_stops_when_the_game_ends() {
    let mut scene = arena();
    let player = scene.entities.iter().find(|it| it.id == "player").unwrap().position;
    let guard = scene.entities.iter_mut().find(|it| it.id == "guard").unwrap();
    guard.position = [player[0] + 1.5, player[1], player[2]];
    let inputs = idle(1_200);
    let replay = Replay::new(&Collector, &scene, &inputs);
    assert!((replay.forces().rumble - 0.25).abs() < 1e-6);

    scene.entities.iter_mut().find(|it| it.id == "guard").unwrap().position = player;
    let mut replay = Replay::new(&Collector, &scene, &inputs);
    replay.step();
    assert_eq!((replay.status(), replay.forces()), (Status::Lost, Forces::default()));
}
