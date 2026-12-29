//! Guards walk between two places and follow the player when they see them.

use forja_core::{Vec3, World};

use crate::{PLAYER, State, player::move_unless_blocked};

const WALK: f32 = 1.5;
const RUN: f32 = 2.6;
/// With this alarm the guards run.
const RUN_ALARM: u32 = 3;

pub fn act(world: &mut World<State>) {
    let Some(target) = world.bodies.get(PLAYER).map(|it| it.position) else { return };
    for id in world.ids_with_tag("guard") {
        let Some(guard) = world.bodies.get(&id) else { continue };
        let sight = guard.number("sight").unwrap_or(3.0) as f32;
        let place = guard.position;
        let sees = place.distance(target) < sight;
        let was_chasing = guard.flag("chasing").unwrap_or(false);
        if sees && !was_chasing {
            world.state.alarm += 1;
            world.emit("alarm", &id);
        }
        let speed = if world.state.alarm >= RUN_ALARM { RUN } else { WALK };
        let way = if sees { target - place } else { round(world, &id) - place };
        if let Some(guard) = world.bodies.get_mut(&id) {
            guard.set("chasing", sees);
        }
        let step = way.clamp_length_max(1.0) * speed / 120.0;
        move_unless_blocked(world, &id, Vec3::new(step.x, 0.0, step.z));
    }
}

/// Where a guard goes when nobody is in sight: one end of its round and then the other.
fn round(world: &mut World<State>, id: &str) -> Vec3 {
    let Some(guard) = world.bodies.get_mut(id) else { return Vec3::ZERO };
    let end = |name: &str| guard.number(name).unwrap_or(0.0) as f32;
    let (from, to) = (end("round_from"), end("round_to"));
    let back = guard.flag("back").unwrap_or(false);
    let goal = if back { from } else { to };
    if (guard.position.x - goal).abs() < 0.1 {
        guard.set("back", !back);
    }
    Vec3::new(goal, 0.0, guard.number("round_z").unwrap_or(0.0) as f32)
}
