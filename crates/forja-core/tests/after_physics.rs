//! What the rules can do as soon as the physics have moved everything, in 2D and in 3D.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_core::{Game, Input, LEVEL_ENTERED, Levels, Replay, Status, World, first_divergence};
use forja_schema::{Diagnostic, InputLog, Scene, parse_scene};
use serde_json::json;

/// Reports each hit from both places, and leaves for another level after `leaves_after` hits.
struct Hits {
    leaves_after: Option<usize>,
}

impl Game for Hits {
    type State = usize;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> usize {
        0
    }
    fn step(&self, world: &mut World<usize>, _: &Input<Self>) {
        report(world, "seen_by_step");
    }
    fn after_physics(&self, world: &mut World<usize>) {
        world.state += report(world, "hit");
        if self.leaves_after.is_some_and(|hits| world.state >= hits) && world.level().is_none() {
            world.enter("next");
        }
    }
    fn status(&self, _: &World<usize>) -> Status {
        Status::Playing
    }
}

fn report(world: &mut World<usize>, kind: &'static str) -> usize {
    let hits = world.began_touching().to_vec();
    hits.iter().for_each(|(one, _)| world.emit(kind, one));
    hits.len()
}

/// Bouncing balls that fall from different heights.
fn scene(space: &str) -> Scene {
    let mut entities = vec![json!({"id": "floor", "position": [0, -0.5, 0], "size": [40, 1, 4],
        "color": [1, 1, 1], "physics": {"motion": "fixed"}})];
    entities.extend((0..8).map(|i| {
        json!({"id": format!("ball_{i}"), "shape": "ball", "size": [0.5, 0.5, 0.5], "color": [1, 1, 1],
            "position": [2 * i - 8, 1.0 + 0.37 * f64::from(i), 0],
            "physics": {"motion": "dynamic", "bounce": 0.6}})
    }));
    let scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0], "physics": {"space": space},
        "camera": {"position": [0, 5, 9], "target": [0, 0, 0],
            "projection": {"kind": "orthographic", "height": 9}},
        "entities": entities});
    parse_scene(&scene.to_string()).unwrap()
}

fn log(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, players: None, spans: Vec::new() }
}

#[test]
fn a_hit_is_reported_in_the_tick_that_shows_it() {
    for space in ["2d", "3d"] {
        let (scene, log) = (scene(space), log(400));
        let game = Hits { leaves_after: None };
        let mut replay = Replay::new(&game, &scene, &log);
        let mut hits = 0;
        loop {
            let before = replay.world().bodies.clone();
            if !replay.step() {
                break;
            }
            let world = replay.world();
            for hit in world.new_events().filter(|it| it.kind == "hit") {
                let speed = |bodies: &BTreeMap<_, _>| {
                    let body: &forja_core::Body = &bodies[&hit.entity];
                    body.velocity.y
                };
                assert!(speed(&before) < 0.0, "{space}: {hit:?} came after the bounce");
                hits += usize::from(speed(&world.bodies) > 0.0);
            }
        }
        assert!(hits >= 16, "{space}: the picture of the tick of a hit shows the bounce: {hits}");
        let ticks_of = |kind| -> Vec<_> {
            let events = replay.world().events().filter(|it| it.kind == kind);
            events.map(|it| (it.tick, it.entity.clone())).collect()
        };
        let late: Vec<_> = ticks_of("hit").into_iter().map(|(tick, id)| (tick + 1, id)).collect();
        assert_eq!(ticks_of("seen_by_step"), late, "{space}");
        assert_eq!(first_divergence(&game, &scene, &log).unwrap(), None);
    }
}

#[test]
fn a_level_can_be_entered_right_after_a_hit() {
    let mut first = scene("3d");
    first.levels = ["next".to_string()].into();
    let next = [("next".to_string(), scene("2d"))].into();
    let (levels, log) = (Levels { first: &first, others: &next }, log(300));
    let game = Hits { leaves_after: Some(1) };
    let mut replay = Replay::new(&game, levels, &log);
    replay.run_until(u64::MAX);
    let world = replay.world();
    assert_eq!((world.level(), world.tick()), (Some("next"), 300));
    let events: Vec<_> = world.events().take(2).map(|it| (it.kind, it.tick)).collect();
    assert_eq!(events, [("hit", events[0].1), (LEVEL_ENTERED, events[0].1)]);
    assert_eq!(first_divergence(&game, levels, &log).unwrap(), None);
}
