//! How the player walks.

use forja_core::{Input, Vec3, World};

use crate::{Action, Keep, PLAYER, State, touches};

const SPEED: f32 = 4.0;
/// Of the speed, while the shield is held.
const BLOCKING: f32 = 0.5;
/// Of the speed, while wet.
const WET: f32 = 0.6;

pub fn walk(world: &mut World<State>, input: &Input<Keep>) {
    let held = |action| f32::from(u8::from(input.is_held(action)));
    let x = held(Action::Right) - held(Action::Left);
    let z = held(Action::Down) - held(Action::Up);
    let mut speed = SPEED;
    if input.is_held(Action::Block) {
        speed *= BLOCKING;
    }
    if world.state.wet > 0 {
        speed *= WET;
    }
    let step = Vec3::new(x, 0.0, z).clamp_length_max(1.0) * speed / 120.0;
    // One side at a time, so that the player slides along a wall.
    for part in [Vec3::new(step.x, 0.0, 0.0), Vec3::new(0.0, 0.0, step.z)] {
        move_unless_blocked(world, PLAYER, part);
    }
}

/// Moves an entity, unless a wall or a closed door is there.
pub fn move_unless_blocked(world: &mut World<State>, id: &str, step: Vec3) {
    if let Some(body) = world.bodies.get_mut(id) {
        body.position += step;
    }
    let solid = world.ids_with_tag("solid");
    if solid.iter().any(|it| it != id && touches(world, id, it))
        && let Some(body) = world.bodies.get_mut(id)
    {
        body.position -= step;
    }
}
