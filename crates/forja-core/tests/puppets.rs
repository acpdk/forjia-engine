//! The rules know where the bones of a puppet are.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_core::{Game, Input, Replay, Simulation, Status, Vec3, World};
use forja_schema::{Diagnostic, InputLog, Scene, parse_scene};
use serde_json::json;

/// Puts `ball` in the hand of `hero`, which lifts its arm at tick 10.
struct Holder;

impl Game for Holder {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        if world.tick() == 10 {
            let hero = world.bodies.get_mut("hero").unwrap();
            hero.animation.as_mut().unwrap().play_once("lift", 10);
        }
        let hand = world.bone("hero", "hand").unwrap().position;
        world.bodies.get_mut("ball").unwrap().position = hand;
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

fn scene() -> Scene {
    let thing =
        |id: &str| json!({"id": id, "position": [4, 1, 0], "size": [1, 2, 1], "color": [1, 1, 1]});
    let mut hero = thing("hero");
    hero["puppet"] = json!({"name": "man"});
    hero["animation"] = json!({"name": "still", "fade": 0});
    let scene = json!({
        "format": 2, "seed": 1, "background": [0, 0, 0],
        "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                   "projection": {"kind": "orthographic", "height": 4}},
        "sheets": {"a": {"image": "a.png", "cell": [8, 8], "animations": {"arm": {"cells": [0]}}}},
        "puppets": {"man": {
            "sheet": "a", "height": 100,
            "bones": {"arm": {"at": [0, 80]}, "hand": {"at": [0, 40], "of": "arm"}},
            "parts": [{"name": "arm", "drawing": "arm", "at": [0, 60], "bones": ["arm"]}],
            "animations": {
                "still": {"ticks": 1, "poses": [{"tick": 0}]},
                "lift": {"ticks": 20, "poses": [
                    {"tick": 0, "turn": {"arm": 0}}, {"tick": 20, "turn": {"arm": 90}}]}}}},
        "entities": [hero, thing("ball")]
    });
    parse_scene(&scene.to_string()).unwrap()
}

/// Where the ball is after `ticks` more.
fn ball_after(replay: &mut Replay<'_, Holder>, ticks: u64) -> Vec3 {
    replay.run_until(replay.world().tick() + ticks);
    replay.world().bodies["ball"].position
}

#[test]
fn a_rule_follows_a_hand_also_after_the_game_is_saved() {
    let (game, scene) = (Holder, scene());
    let idle = InputLog { format: 1, ticks: 100, players: None, spans: Vec::new() };
    let mut whole = Replay::new(&game, &scene, &idle);
    assert!(ball_after(&mut whole, 10).distance(Vec3::new(4.0, 0.8, 0.0)) < 1e-5, "at rest");
    let halfway = ball_after(&mut whole, 11);
    assert!(4.3 < halfway.x && halfway.x < 4.7, "{halfway}");
    let saved = whole.world().save().unwrap();
    let up = ball_after(&mut whole, 20);
    assert!(up.distance(Vec3::new(4.8, 1.6, 0.0)) < 1e-5, "the arm is up: {up}");

    let resumed = Simulation::resume(&game, &scene, &saved).unwrap();
    let rest = InputLog { ticks: 20, ..idle.clone() };
    let mut resumed = Replay::of(resumed, &rest);
    resumed.run_until(u64::MAX);
    assert_eq!(resumed.world().hash().unwrap(), whole.world().hash().unwrap());
}

#[test]
fn a_puppet_that_looks_to_the_other_side_has_its_bones_there() {
    let game = Holder;
    let mut scene = scene();
    let actor = scene.entities[0].puppet.as_mut().unwrap();
    actor.flipped = true;
    actor.turn.insert("arm".to_string(), 90.0);
    let simulation = Simulation::new(&game, &scene);
    let world = simulation.world();
    let hand = world.bone("hero", "hand").unwrap();
    assert!(hand.position.distance(Vec3::new(3.2, 1.6, 0.0)) < 1e-5);
    assert!(hand.right.distance(Vec3::Y) < 1e-5);
    assert_eq!(world.bones("hero").into_keys().collect::<Vec<_>>(), ["arm", "hand"]);
    assert_eq!(world.bones("ball").len(), 0);
    assert_eq!(world.bone("hero", "tail"), None);
}
