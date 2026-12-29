//! What goes on by itself: poison, water and rest.

use forja_core::World;

use crate::{PLAYER, State, change_health};

/// Health lost in each tick of poison: 6 in a second.
const POISON: f64 = 0.05;
/// Ticks without a hit after which the health comes back.
const REST: u32 = 360;
/// Health that comes back in each tick: 3 in a second.
const HEALING: f64 = 0.025;

pub fn pass(world: &mut World<State>) {
    if world.state.poison > 0 {
        world.state.poison -= 1;
        world.state.calm = 0;
        change_health(world, PLAYER, -POISON);
    }
    world.state.wet = world.state.wet.saturating_sub(1);
    world.state.calm += 1;
    if world.state.calm > REST {
        change_health(world, PLAYER, HEALING);
    }
}
