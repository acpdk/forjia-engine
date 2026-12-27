//! Collect every coin before the guard, who wanders at random, touches you.

use std::collections::BTreeSet;

use forja_core::{Game, Status, TICK_SECONDS, TICKS_PER_SECOND, Vec3, World};
use forja_schema::{Diagnostic, Scene};
use serde::Serialize;

const PLAYER: &str = "player";
const GUARD: &str = "guard";
const COIN: &str = "coin";
const PLAYER_SPEED: f32 = 4.0;
const GUARD_SPEED: f32 = 2.0;
/// The guard may turn once per second.
const TICKS_BETWEEN_TURNS: u64 = TICKS_PER_SECOND as u64;
/// Half the side of the square nobody can leave.
const ARENA_HALF: f32 = 5.0;

/// The rules of the game.
pub struct Collector;

/// What the rules remember between ticks.
#[derive(Clone, Default, Serialize)]
pub struct Score {
    /// Coins collected so far.
    pub coins: u32,
    /// Whether the guard touched the player.
    pub caught: bool,
    /// Where the guard walks.
    pub guard_direction: Vec3,
}

impl Game for Collector {
    type State = Score;
    const ACTIONS: &'static [&'static str] = &["left", "right", "up", "down"];

    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic> {
        let count = |tag| scene.entities.iter().filter(|e| e.tags.contains(tag)).count();
        let mut found = Vec::new();
        for id in [PLAYER, GUARD] {
            if !scene.entities.iter().any(|entity| entity.id == id) {
                found.push(Diagnostic::new(
                    "missing_entity",
                    "entities",
                    format!("there is no entity with id `{id}`"),
                    format!("Add an entity with \"id\": \"{id}\"."),
                ));
            }
        }
        if count(COIN) == 0 {
            found.push(Diagnostic::new(
                "missing_coin",
                "entities",
                "no entity has the tag `coin`, so the game cannot be won",
                "Add at least one entity with \"tags\": [\"coin\"].",
            ));
        }
        found
    }

    fn step(&self, world: &mut World<Score>, actions: &BTreeSet<&str>) {
        walk(world, PLAYER, direction_of(actions) * PLAYER_SPEED);
        if world.tick.is_multiple_of(TICKS_BETWEEN_TURNS) {
            world.state.guard_direction = random_direction(world);
        }
        walk(world, GUARD, world.state.guard_direction * GUARD_SPEED);
        collect_coins(world);
        if touches(world, PLAYER, GUARD) {
            world.state.caught = true;
            world.emit("player_caught", PLAYER);
        }
    }

    fn status(&self, world: &World<Score>) -> Status {
        if world.state.caught {
            Status::Lost
        } else if world.ids_with_tag(COIN).is_empty() {
            Status::Won
        } else {
            Status::Playing
        }
    }
}

fn direction_of(actions: &BTreeSet<&str>) -> Vec3 {
    let axis = |negative, positive| {
        f32::from(u8::from(actions.contains(positive)))
            - f32::from(u8::from(actions.contains(negative)))
    };
    Vec3::new(axis("left", "right"), 0.0, axis("up", "down")).normalize_or_zero()
}

fn random_direction(world: &mut World<Score>) -> Vec3 {
    match world.random_u32() % 4 {
        0 => Vec3::X,
        1 => Vec3::NEG_X,
        2 => Vec3::Z,
        _ => Vec3::NEG_Z,
    }
}

fn walk(world: &mut World<Score>, id: &str, velocity: Vec3) {
    if let Some(body) = world.bodies.get_mut(id) {
        let moved = body.position + velocity * TICK_SECONDS;
        let limit = Vec3::new(ARENA_HALF, f32::MAX, ARENA_HALF);
        body.position = moved.clamp(-limit, limit);
    }
}

fn collect_coins(world: &mut World<Score>) {
    for coin in world.ids_with_tag(COIN) {
        if touches(world, PLAYER, &coin) {
            world.bodies.remove(&coin);
            world.state.coins = world.state.coins.saturating_add(1);
            world.emit("coin_collected", &coin);
        }
    }
}

fn touches(world: &World<Score>, first: &str, second: &str) -> bool {
    let (first, second) = (world.bodies.get(first), world.bodies.get(second));
    first.zip(second).is_some_and(|(first, second)| first.overlaps(second))
}
