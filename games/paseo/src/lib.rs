//! A camera that goes through the entities `eye_0`, `eye_1`..., looking at `look_0`, `look_1`...,
//! which are far below the ground so that nobody sees them. `seconds` of `eye_0` is how long each
//! part takes. Entities tagged `flame` shake their light.

#![forbid(unsafe_code)]
#![allow(clippy::arithmetic_side_effects, clippy::cast_possible_truncation, clippy::cast_precision_loss, clippy::cast_sign_loss, clippy::as_conversions)]

use forja_core::{Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, Scene};
use serde::{Deserialize, Serialize};

/// The rules.
pub struct Walk;

/// The light that each flame had at the start, and the points of the way.
#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Kept {
    flames: Vec<(String, [f32; 3])>,
    eyes: Vec<Vec3>,
    looks: Vec<Vec3>,
    seconds: f32,
}

/// Points are given this much lower.
const DEPTH: Vec3 = Vec3::new(0.0, 500.0, 0.0);

fn points(scene: &Scene, name: &str) -> Vec<Vec3> {
    (0..64)
        .map_while(|it| scene.entities.iter().find(|e| e.id == format!("{name}_{it}")))
        .map(|it| Vec3::from(it.position) + DEPTH)
        .collect()
}

fn along(points: &[Vec3], at: f32) -> Option<Vec3> {
    let last = points.len().checked_sub(1)?;
    let at = at.clamp(0.0, last as f32);
    let index = (at as usize).min(last.saturating_sub(1));
    let part = at - index as f32;
    let get = |it: usize| points.get(it.min(last)).copied();
    let (a, b, c, d) = (get(index.saturating_sub(1))?, get(index)?, get(index + 1)?, get(index + 2)?);
    let (t2, t3) = (part * part, part * part * part);
    Some(0.5 * (2.0 * b + (c - a) * part + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (3.0 * b - a - 3.0 * c + d) * t3))
}

impl Game for Walk {
    type State = Kept;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn start(&self, scene: &Scene) -> Kept {
        let flames = scene.entities.iter().filter(|it| it.tags.contains("flame"));
        let seconds = scene.entities.iter().find(|it| it.id == "eye_0").map_or(4.0, |it| it.size[0]);
        Kept {
            flames: flames.filter_map(|it| Some((it.id.clone(), it.lamp.as_ref()?.color))).collect(),
            eyes: points(scene, "eye"),
            looks: points(scene, "look"),
            seconds,
        }
    }

    fn step(&self, world: &mut World<Kept>, _: &Input<Self>) {
        let time = world.tick() as f32 / 60.0;
        for (index, (id, color)) in world.state.flames.clone().into_iter().enumerate() {
            let at = time * 9.0 + index as f32 * 40.0;
            let wave = (at.sin() + (at * 1.73).sin() + (at * 0.41).sin()) / 3.0;
            if let Some(lamp) = world.bodies.get_mut(&id).and_then(|it| it.lamp.as_mut()) {
                lamp.color = color.map(|it| it * (1.0 + 0.09 * wave));
            }
        }
        let last = world.state.eyes.len().saturating_sub(1) as f32;
        let mut at = time / world.state.seconds;
        // It starts and stops softly.
        if at < 0.5 { at = at * at; at += 0.0; } else { at -= 0.25; }
        let left = last - at;
        if left < 0.25 { at = last - 0.25 * (-(0.25 - left) / 0.25).exp(); }
        if let (Some(eye), Some(look)) = (along(&world.state.eyes, at), along(&world.state.looks, at)) {
            world.camera.position = eye.into();
            world.camera.target = look.into();
        }
    }

    fn status(&self, _: &World<Kept>) -> Status {
        Status::Playing
    }
}
