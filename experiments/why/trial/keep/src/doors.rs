//! Gates that need a key, and the way out.

use forja_core::World;

use crate::{PLAYER, State, touches};

/// A gate opens when the player is this near, in metres from centre to centre.
const NEAR: f32 = 1.6;

pub fn open(world: &mut World<State>) {
    for id in world.ids_with_tag("gate") {
        let (gate, player) = (world.bodies.get(&id), world.bodies.get(PLAYER));
        let distance = gate.zip(player).map(|(a, b)| a.position.distance(b.position));
        if world.state.keys > 0 && distance.is_some_and(|it| it < NEAR) {
            world.state.keys -= 1;
            world.emit("gate_opened", &id);
            world.bodies.remove(&id);
        }
    }
}

pub fn leave(world: &mut World<State>) {
    if world.ids_with_tag("exit").iter().any(|exit| touches(world, PLAYER, exit)) {
        world.state.escaped = true;
        world.emit("escaped", PLAYER);
    }
}
