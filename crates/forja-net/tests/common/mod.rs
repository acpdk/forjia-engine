//! Four players who push balls and each other.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_core::{Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, Scene, parse_scene};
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
