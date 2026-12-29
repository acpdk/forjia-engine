//! Strikes of the player and hits of the guards.

use forja_core::{Input, World};

use crate::{Action, Keep, PLAYER, State, change_health, health};

/// Metres from centre to centre.
const REACH: f32 = 1.5;
const STRIKE_DAMAGE: f64 = 20.0;
const STRIKE_WAIT: u32 = 60;
/// What a guard waits between two hits, in ticks.
const GUARD_WAIT: f64 = 90.0;
/// What the shield stops of a hit, from 0 to 1.
const SHIELD: f64 = 0.8;

pub fn strike(world: &mut World<State>, input: &Input<Keep>) {
    world.state.strike_wait = world.state.strike_wait.saturating_sub(1);
    if !input.is_held(Action::Strike) || world.state.strike_wait > 0 {
        return;
    }
    world.state.strike_wait = STRIKE_WAIT;
    for id in in_reach(world) {
        change_health(world, &id, -STRIKE_DAMAGE);
        if health(world, &id) <= 0.0 {
            world.emit("guard_beaten", &id);
            world.bodies.remove(&id);
            world.state.gold += 5;
        }
    }
}

pub fn guards_hit(world: &mut World<State>, input: &Input<Keep>) {
    for id in in_reach(world) {
        let Some(guard) = world.bodies.get_mut(&id) else { continue };
        let wait = guard.number("wait").unwrap_or(0.0);
        if wait > 0.0 {
            guard.set("wait", wait - 1.0);
            continue;
        }
        guard.set("wait", GUARD_WAIT);
        let strength = guard.number("strength").unwrap_or(10.0);
        hurt(world, strength, input.is_held(Action::Block));
    }
}

/// Takes a hit from the health of the player, less what the shield and the armour stop.
fn hurt(world: &mut World<State>, strength: f64, blocked: bool) {
    let shield = if blocked { 1.0 - SHIELD } else { 1.0 };
    let damage = strength * shield * (1.0 - world.state.armour);
    change_health(world, PLAYER, -damage);
    world.state.calm = 0;
    world.emit("hit", PLAYER);
}

fn in_reach(world: &World<State>) -> Vec<String> {
    let Some(player) = world.bodies.get(PLAYER) else { return Vec::new() };
    let mut guards = world.ids_with_tag("guard");
    guards.retain(|id| {
        world.bodies.get(id).is_some_and(|it| it.position.distance(player.position) < REACH)
    });
    guards
}
