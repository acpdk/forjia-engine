//! Four players who push balls and each other.
#![allow(dead_code, reason = "each test uses a part")]
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_core::{Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, InputLog, InputSpan, Scene, parse_scene};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const PLAYERS: usize = 4;
pub const SECOND: u64 = 120;

pub struct Shove;

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Shots {
    /// Presses of each player.
    pub count: [u32; PLAYERS],
    pub held: [bool; PLAYERS],
    pub present: [bool; PLAYERS],
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stick {
    X,
    Z,
}

impl Game for Shove {
    type State = Shots;
    type Action = ();
    type Axis = Stick;
    const ACTIONS: &'static [(&'static str, ())] = &[("shoot", ())];
    const AXES: &'static [(&'static str, Stick)] = &[("x", Stick::X), ("z", Stick::Z)];
    const PLAYERS: usize = PLAYERS;

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> Shots {
        Shots::default()
    }
    fn step(&self, world: &mut World<Shots>, input: &Input<Self>) {
        for number in 0..PLAYERS {
            let player = input.player(number);
            world.state.present[number] = player.is_some();
            let way = player.map_or(Vec3::ZERO, |it| {
                Vec3::new(it.axis(Stick::X), 0.0, it.axis(Stick::Z)).clamp_length_max(1.0)
            });
            let body = world.bodies.get_mut(&format!("player_{number}")).unwrap();
            let wanted = way * 6.0;
            // Nobody stops at once.
            let change = (Vec3::new(wanted.x, body.velocity.y, wanted.z) - body.velocity) * 0.1;
            body.velocity += change;
            let shoots = player.is_some_and(|it| it.is_held(()));
            if shoots && !world.state.held[number] {
                world.state.count[number] += 1;
            }
            world.state.held[number] = shoots;
        }
    }
    fn status(&self, _: &World<Shots>) -> Status {
        Status::Playing
    }
}

pub fn owner(id: &str) -> Option<usize> {
    id.strip_prefix("player_")?.parse().ok()
}

pub fn scene(balls: usize) -> Scene {
    let wall = |id: &str, position: [f32; 3], size: [f32; 3]| json!({"id": id, "position": position, "size": size, "physics": {"motion": "fixed"}});
    let mut entities = vec![
        wall("floor", [0.0, -0.5, 0.0], [24.0, 1.0, 24.0]),
        wall("east", [12.5, 1.0, 0.0], [1.0, 4.0, 26.0]),
        wall("west", [-12.5, 1.0, 0.0], [1.0, 4.0, 26.0]),
        wall("south", [0.0, 1.0, 12.5], [26.0, 4.0, 1.0]),
        wall("north", [0.0, 1.0, -12.5], [26.0, 4.0, 1.0]),
    ];
    for number in 0..PLAYERS {
        let place = [number as f32 * 3.0 - 4.5, 0.5, -8.0];
        entities
            .push(json!({"id": format!("player_{number}"), "position": place, "size": [1, 1, 1],
            "shape": "ball", "physics": {"motion": "dynamic"}}));
    }
    for number in 0..balls {
        let place = [(number % 6) as f32 * 1.5 - 4.0, 0.5, (number / 6) as f32 * 1.5 - 3.0];
        entities.push(
            json!({"id": format!("ball_{number}"), "position": place, "size": [0.8, 0.8, 0.8],
            "shape": "ball", "physics": {"motion": "dynamic"}}),
        );
    }
    for entity in &mut entities {
        entity["color"] = json!([1, 1, 1]);
        entity["tags"] = json!([]);
    }
    let scene = json!({"format": 2, "seed": 3, "background": [0, 0, 0], "entities": entities,
        "physics": {"space": "3d", "gravity": [0, -9.81, 0]},
        "camera": {"position": [0, 20, 12], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 50}}});
    parse_scene(&scene.to_string()).unwrap()
}

/// Each player turns a few times each second, as people do, and shoots for a moment now and then.
pub fn busy_players(seconds: u64) -> InputLog {
    let mut spans = Vec::new();
    for player in 0..PLAYERS {
        let mut dice = 7_u64 + player as u64 * 13;
        // The first moment is for the connections to settle.
        let mut from = SECOND / 2;
        while from < seconds * SECOND {
            dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
            let to = (from + 20 + (dice >> 33) % 60).min(seconds * SECOND);
            let share = |shift: u32| ((dice >> shift) % 201) as f32 / 100.0 - 1.0;
            let axes = [("x".to_string(), share(20)), ("z".to_string(), share(40))].into();
            spans.push(InputSpan { from, to, player, actions: Default::default(), axes });
            let actions = ["shoot".to_string()].into();
            let end = (from + 2).min(to);
            spans.push(InputSpan { from, to: end, player, actions, axes: Default::default() });
            from = to;
        }
    }
    InputLog { format: 1, ticks: seconds * SECOND, players: None, spans }
}
