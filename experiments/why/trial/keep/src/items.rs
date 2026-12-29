//! What the player takes from the ground.

use forja_core::World;

use crate::{PLAYER, State, change_health, touches};

const POTION: f64 = 30.0;
/// Each piece of armour stops this share of a hit, and all of them 0.6 at most.
const ARMOUR: f64 = 0.2;
const MOST_ARMOUR: f64 = 0.6;

pub fn take(world: &mut World<State>) {
    for id in world.ids_with_tag("item") {
        if !touches(world, PLAYER, &id) {
            continue;
        }
        let Some(item) = world.bodies.get(&id) else { continue };
        let kind = item.text("kind").unwrap_or_default().to_string();
        let amount = item.number("amount").unwrap_or(1.0);
        match kind.as_str() {
            "key" => world.state.keys += 1,
            "gold" => world.state.gold += amount as u32,
            "potion" => {
                change_health(world, PLAYER, POTION);
                world.state.poison = 0;
            }
            "armour" => {
                let armour = world.state.armour + ARMOUR;
                world.state.armour = armour.min(MOST_ARMOUR);
            }
            _ => continue,
        }
        world.emit("taken", &id);
        world.bodies.remove(&id);
    }
}
