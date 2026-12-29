use std::collections::BTreeMap;

use forja_core::{Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, InputLog, Scene, parse_scene};
use serde::{Deserialize, Serialize};

/// Many entities that the rules move one by one. They hurt the player, who dies late.
pub struct Crowd;

#[derive(Serialize, Deserialize)]
pub struct Life {
    pub health: f64,
}

impl Game for Crowd {
    type State = Life;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];
    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> Life {
        Life { health: 100.0 }
    }
    fn step(&self, world: &mut World<Life>, _: &Input<Self>) {
        let tick = world.tick();
        for id in world.ids_with_tag("walker") {
            if let Some(body) = world.bodies.get_mut(&id) {
                // Each one turns at its own time.
                let turn = 200 + body.size.y as u64;
                let way = if (tick / turn).is_multiple_of(2) { 1.0 } else { -1.0 };
                body.position.x += way * 0.01;
            }
        }
        let Some(player) = world.bodies.get("player") else { return };
        let bites = world.bodies.iter().any(|(id, it)| id != "player" && it.overlaps(player));
        if bites {
            world.state.health -= 0.05;
            if tick.is_multiple_of(120) {
                world.emit("bitten", "player");
            }
        }
    }
    fn status(&self, world: &World<Life>) -> Status {
        if world.state.health <= 0.0 { Status::Lost } else { Status::Playing }
    }
}

pub fn scene(walkers: usize, physics: bool) -> Scene {
    let mut all = vec![serde_json::json!({"id": "player", "position": [0, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1]})];
    for i in 0..walkers {
        let far = 2.2 + (i as f64) * 1.2;
        let mut one = serde_json::json!({"id": format!("walker_{i:04}"), "tags": ["walker"], "position": [-far, 0, 0],
            "size": [1, 1.0 + (i % 50) as f64, 1], "color": [1, 0, 0]});
        if physics {
            one["position"] = serde_json::json!([(i % 20) as f64 * 1.5, 5 + i / 20 * 2, 0]);
            one["tags"] = serde_json::json!([]);
            one["size"] = serde_json::json!([1, 1, 1]);
            one["physics"] = serde_json::json!({"motion": "dynamic"});
        }
        all.push(one);
    }
    let mut scene = serde_json::json!({"format": 1, "seed": 1, "background": [0, 0, 0], "camera": {"position": [0, 1, 1],
        "target": [0, 0, 0], "projection": {"kind": "orthographic", "height": 1}}, "entities": all});
    if physics {
        scene["physics"] = serde_json::json!({"space": "2d"});
        let floor = serde_json::json!({"id": "floor", "position": [15, -1, 0], "size": [60, 1, 1], "color": [1, 1, 1], "physics": {"motion": "fixed"}});
        scene["entities"].as_array_mut().unwrap().push(floor);
    }
    parse_scene(&scene.to_string()).unwrap()
}

pub fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, spans: Vec::new() }
}

#[allow(dead_code)]
pub type Unused = BTreeMap<u8, Vec3>;
