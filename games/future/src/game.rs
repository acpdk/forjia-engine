//! A yard with jars that break, and as many loose crates as asked for.

use forja_core::{Body, Game, Input, Status, World};
use forja_schema::{
    Breaks, Diagnostic, EntityPhysics, InputFrame, Motion, Scene, Shape, parse_scene,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub struct Yard;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct State {
    pub shots: u32,
    pub fired_at: u64,
    /// A jar falls from the sky this often; never with 0.
    pub falls_every: u64,
    pub pieces: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Fire,
    Smash,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Axis {
    X,
    Z,
}

impl Game for Yard {
    type State = State;
    type Action = Action;
    type Axis = Axis;
    const ACTIONS: &'static [(&'static str, Action)] =
        &[("fire", Action::Fire), ("smash", Action::Smash)];
    const AXES: &'static [(&'static str, Axis)] = &[("x", Axis::X), ("z", Axis::Z)];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, scene: &Scene) -> State {
        // The seed of the scene says what falls: 1000 * ticks + pieces.
        let (falls_every, pieces) = (scene.seed / 1000, (scene.seed % 1000) as u32);
        State { falls_every, pieces, ..State::default() }
    }
    fn step(&self, world: &mut World<State>, input: &Input<Self>) {
        let tick = world.tick();
        let wanted = Vec3::new(input.axis(Axis::X), 0.0, input.axis(Axis::Z)) * 6.0;
        let mut at = Vec3::ZERO;
        if let Some(player) = world.bodies.get_mut("player") {
            let speed = (wanted - player.velocity).with_y(0.0).clamp_length_max(0.4);
            player.velocity += speed;
            at = player.position;
        }
        world.camera.position = (at + Vec3::new(0.0, 7.0, 11.0)).into();
        world.camera.target = at.into();
        let nearest = |world: &World<State>| {
            let jars = world.ids_with_tag("jar").into_iter();
            let jars = jars.map(|id| (world.bodies[&id].position.distance(at), id));
            jars.min_by(|a, b| a.0.total_cmp(&b.0)).map(|it| it.1)
        };
        let is_ready = tick >= world.state.fired_at + 40 || world.state.shots == 0;
        if (input.is_held(Action::Fire) || input.is_held(Action::Smash)) && is_ready {
            world.state.shots += 1;
            world.state.fired_at = tick;
            if let Some(jar) = nearest(world) {
                let to = world.bodies[&jar].position;
                if input.is_held(Action::Smash) {
                    world.break_apart(&jar, Some(at));
                } else {
                    // Flies about a third of a second, whatever the distance.
                    let from = at + Vec3::Y * 1.5;
                    let shot = Body {
                        shape: Shape::Ball,
                        size: Vec3::splat(0.4),
                        position: from,
                        velocity: (to - from) * 3.0 + Vec3::Y * 1.6,
                        physics: Some(physics(20_000.0)),
                        ..Body::default()
                    };
                    world.bodies.insert(format!("shot-{}", world.state.shots), shot);
                }
            }
        }
        if tick % 120 == 0 {
            // Without this the heap falls asleep and costs nothing.
            for (_, body) in world.bodies.iter_mut().filter(|(id, _)| id.starts_with("crate-")) {
                body.velocity.y += 3.0;
            }
        }
        let state = &world.state;
        if state.falls_every > 0 && tick % state.falls_every == 0 {
            let x = (world.random_u32() % 20) as f32 - 10.0;
            let jar = jar(Vec3::new(x, 5.0, -4.0), world.state.pieces);
            world.bodies.insert(format!("falling-{tick}"), jar);
        }
    }
    fn status(&self, _: &World<State>) -> Status {
        Status::Playing
    }
}

fn physics(density: f32) -> EntityPhysics {
    EntityPhysics { motion: Motion::Dynamic, density, ..EntityPhysics::new(Motion::Dynamic) }
}

fn jar(position: Vec3, pieces: u32) -> Body {
    Body {
        tags: ["jar".to_string()].into(),
        shape: Shape::Ball,
        size: Vec3::splat(1.0),
        position,
        color: [0.8, 0.4, 0.2],
        physics: Some(physics(1_000.0)),
        breaks: Some(Breaks { pieces, hit_speed: Some(3.0), lasts: Some(1.0) }),
        ..Body::default()
    }
}

/// `look` is the one of the scene.
pub fn scene(crates: u32, falls_every: u64, pieces: u32, look: serde_json::Value) -> Scene {
    let mut entities = vec![
        json!({"id":"ground","position":[0,-0.5,0],"size":[120,1,120],"color":[0.3,0.32,0.35],
               "physics":{"motion":"fixed"}}),
        json!({"id":"player","shape":"ball","position":[0,0.5,4],"size":[1,1,1],"color":[0.2,0.5,0.9],
               "physics":{"motion":"dynamic","density":3}}),
    ];
    for jar in 0..60 {
        let (x, z) = ((jar % 12) as f32 * 3.0 - 16.5, -8.0 - (jar / 12) as f32 * 3.0);
        entities.push(json!({"id":format!("jar-{jar}"),"tags":["jar"],"shape":"ball",
            "position":[x,0.5,z],"size":[1,1,1],"color":[0.8,0.4,0.2],"physics":{"motion":"dynamic"},
            "breaks":{"pieces":pieces,"hit_speed":3,"lasts":1}}));
    }
    // A heap that keeps falling over itself.
    for it in 0..crates {
        let (x, z, y) = (it % 20, (it / 20) % 20, it / 400);
        let turn = (it * 37 % 90) as f32;
        entities.push(json!({"id":format!("crate-{it}"),"position":[20.0 + x as f32 * 1.45 + (y % 3) as f32 * 0.2,
            0.8 + y as f32 * 1.45, z as f32 * 1.45],"rotation":[0,turn,0],"size":[0.8,0.8,0.8],
            "color":[0.6,0.5,0.3],"physics":{"motion":"dynamic"}}));
    }
    let scene = json!({"format":1,"seed":falls_every * 1000 + u64::from(pieces),
        "background":[0.5,0.62,0.78],
        "camera":{"position":[0,7,15],"target":[0,0,4],"projection":{"kind":"perspective","fov_degrees":50}},
        "sun":{"direction":[0.6,0.7,0.35],"color":[0.8,0.75,0.65],"ambient":[0.14,0.17,0.22]},
        "look":look,
        "physics":{"space":"3d","gravity":[0,-9.81,0]},"entities":entities});
    parse_scene(&scene.to_string()).unwrap_or_else(|found| panic!("{found:?}"))
}

/// What a restless player does: turns every 0.2 to 0.8 s and presses `action` about once per second.
pub fn inputs(ticks: u64, action: Option<&str>) -> Vec<InputFrame> {
    let mut state = 0x9E37_79B9_u32;
    let mut random = move |most: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % most
    };
    let (mut axes, mut turn_at, mut press_at) = ((0.0, 0.0), 0, 60_u64);
    let mut frames = Vec::new();
    for tick in 0..ticks {
        if tick == turn_at {
            axes = (random(3) as f32 - 1.0, random(3) as f32 - 1.0);
            turn_at = tick + 24 + u64::from(random(72));
        }
        if tick > press_at + 6 {
            press_at = tick + 60 + u64::from(random(80));
        }
        let mut frame = InputFrame::default();
        frame.axes.insert("x".to_string(), axes.0);
        frame.axes.insert("z".to_string(), axes.1);
        if let Some(action) = action.filter(|_| tick >= press_at) {
            frame.actions.insert(action.to_string());
        }
        frames.push(frame);
    }
    frames
}
