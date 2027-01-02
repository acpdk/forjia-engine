//! Smoke that fills rooms: `cloud.rs` moves it, and `smoke.wgsl` draws it.

#![forbid(unsafe_code)]

mod cloud;

pub use cloud::{Cloud, seen_through};
use forja_core::{Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, Scene};

/// The smoke of the grenade of the scene.
pub const CLOUD: Cloud = Cloud { room: "smoke", volume: 110.0, fill: 0.7, life: 20.0 };
const GRENADE: &str = "grenade";

/// The rules: a grenade that smokes since the beginning.
pub struct Example;

impl Game for Example {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic> {
        let has = |id: &str| scene.entities.iter().any(|it| it.id == id);
        let missing = [CLOUD.room, GRENADE].into_iter().filter(|id| !has(id));
        let say =
            |id| Diagnostic::new("missing_entity", "entities", format!("no `{id}`"), "Add it.");
        missing.map(say).collect()
    }

    fn start(&self, _scene: &Scene) {}

    fn step(&self, world: &mut World<()>, _input: &Input<Self>) {
        let from = world.bodies.get(GRENADE).map_or(Vec3::ZERO, |it| it.position);
        let seconds = world.tick() as f32 * Self::TICK_SECONDS;
        CLOUD.step(world, from, (seconds, Self::TICK_SECONDS));
    }

    fn status(&self, _world: &World<()>) -> Status {
        Status::Playing
    }
}
