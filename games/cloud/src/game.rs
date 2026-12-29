//! A walk with three kinds of camera. People walk by themselves.

use forja_core::{Game, Input, Status, World};
use forja_schema::{Camera, Diagnostic, Projection, Scene};
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub struct Walk;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct State {
    pub kind: u32,
}

impl Game for Walk {
    type State = State;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, scene: &Scene) -> State {
        State { kind: scene.seed as u32 }
    }
    fn step(&self, world: &mut World<State>, _: &Input<Self>) {
        let seconds = world.tick() as f32 / 120.0;
        for (name, speed) in [("person_walk", 1.4), ("person_run", 3.0)] {
            if let Some(body) = world.bodies.get_mut(name) {
                let front = body.rotation * Vec3::Z;
                body.position += front * speed / 120.0;
            }
        }
        world.camera = camera(world.state.kind, seconds);
    }
    fn status(&self, _: &World<State>) -> Status {
        Status::Playing
    }
}

/// 0 stands still, 1 is seen from the eyes and turns as with a mouse, 2 goes around a person from behind.
pub fn camera(kind: u32, t: f32) -> Camera {
    let eye = |at: Vec3, yaw: f32, pitch: f32| {
        let to = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos());
        (at, at + to * 5.0)
    };
    let (position, target) = match kind {
        0 => (Vec3::new(-2.6, 1.6, 5.6), Vec3::new(0.0, 0.95, -0.5)),
        1 => {
            // Slow aim, and a fast turn of 60 degrees in a quarter of a second, there and back.
            let turn = |from: f32| {
                let x = ((t - from) / 0.25).clamp(0.0, 1.0);
                x * x * (3.0 - 2.0 * x)
            };
            let fast = 60_f32.to_radians() * (turn(0.8) - turn(1.9));
            let yaw = fast + 0.12 * (t * 3.1).sin() - 0.2;
            let at = Vec3::new(-1.5 + 1.2 * (t * 1.7).sin(), 1.65, 6.5 - 1.6 * t);
            eye(at, yaw, -0.06 + 0.04 * (t * 2.3).sin())
        }
        _ => {
            let person = Vec3::new(0.5 - 0.5 * t, 1.2, 1.5 - 1.0 * t);
            let yaw = 0.9 * (t * 1.6).sin();
            let back = Vec3::new(yaw.sin(), 0.35, yaw.cos()) * 3.6;
            (person + back, person)
        }
    };
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    Camera { position: position.into(), target: target.into(), projection }
}
