//! The example files play the same on every computer and in both build profiles.
#![allow(clippy::unwrap_used)]

use forja_core::{Game, Simulation, Status, action_names, first_divergence};
use forja_schema::{InputLog, Scene, parse_input_log, parse_scene};
use minimal::Collector;

const ARENA: &str = include_str!("../scenes/arena.json");
const WIN: &str = include_str!("../inputs/win.json");
const WIN_TICKS: u64 = 172;
/// Changes only when the rules, the example files or the simulation change.
const WIN_HASH: u64 = 0xdced_01c3_94a2_6fbf;

fn arena() -> Scene {
    parse_scene(ARENA).unwrap()
}

fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, spans: Vec::new() }
}

#[test]
fn the_example_inputs_win_with_the_recorded_result() {
    let inputs = parse_input_log(WIN, &action_names::<Collector>()).unwrap();
    let mut simulation = Simulation::new(&Collector, &arena(), &inputs);
    simulation.run_until(u64::MAX);
    assert_eq!(simulation.status(), Status::Won);
    assert_eq!(simulation.world().tick(), WIN_TICKS);
    assert_eq!(simulation.world().hash().unwrap(), WIN_HASH);
}

#[test]
fn both_plays_are_identical() {
    let inputs = parse_input_log(WIN, &action_names::<Collector>()).unwrap();
    assert_eq!(first_divergence(&Collector, &arena(), &inputs).unwrap(), None);
}

#[test]
fn touching_the_guard_loses() {
    let mut scene = arena();
    let guard = scene.entities.iter().find(|entity| entity.id == "guard").unwrap().position;
    scene.entities.iter_mut().find(|entity| entity.id == "player").unwrap().position = guard;
    let inputs = idle(10);
    let mut simulation = Simulation::new(&Collector, &scene, &inputs);
    simulation.run_until(u64::MAX);
    assert_eq!(simulation.status(), Status::Lost);
    assert_eq!(simulation.world().tick(), 1);
}

#[test]
fn nobody_leaves_the_arena() {
    let inputs = idle(20_000);
    let mut simulation = Simulation::new(&Collector, &arena(), &inputs);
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
