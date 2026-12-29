//! Fire, spikes, mushrooms and water.

use forja_core::World;

use crate::{PLAYER, State, change_health, touches};

/// Health lost in each tick in the fire: 18 in a second.
const FIRE: f64 = 0.15;
const SPIKES: f64 = 15.0;
/// How long a mushroom poisons, in ticks.
const POISON_TICKS: u32 = 240;
/// How long the player stays wet after leaving the water, in ticks.
const WET_TICKS: u32 = 120;

pub fn touch(world: &mut World<State>) {
    for id in world.ids_with_tag("hazard") {
        let touched = touches(world, PLAYER, &id);
        let Some(hazard) = world.bodies.get_mut(&id) else { continue };
        let began = touched && !hazard.flag("touched").unwrap_or(false);
        hazard.set("touched", touched);
        let kind = hazard.text("kind").unwrap_or_default().to_string();
        match kind.as_str() {
            "fire" if touched && world.state.wet == 0 => {
                world.state.calm = 0;
                change_health(world, PLAYER, -FIRE);
            }
            "spikes" if began => {
                world.state.calm = 0;
                change_health(world, PLAYER, -SPIKES);
                world.emit("spiked", PLAYER);
            }
            "mushroom" if began => {
                world.state.poison = POISON_TICKS;
                world.emit("poisoned", PLAYER);
            }
            "water" if touched => {
                world.state.wet = WET_TICKS;
                // Water washes the poison off.
                world.state.poison = 0;
            }
            _ => {}
        }
    }
}
