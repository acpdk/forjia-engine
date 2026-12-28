//! Ride the lift, push the crates out of the way and reach the goal. The same rules play a level in
//! 2D and one in 3D: the physics of the scene decide.

#![forbid(unsafe_code)]

use forja_core::{Game, Input, Ray, Status, Vec3, World};
use forja_schema::{Diagnostic, Scene};
use serde::{Deserialize, Serialize};

const PLAYER: &str = "player";
const GOAL: &str = "goal";
const LIFT: &str = "lift";
const PLAYER_SPEED: f32 = 4.0;
const JUMP_SPEED: f32 = 5.0;
const LIFT_SPEED: f32 = 1.0;
/// The lift goes up during this time, and then down.
const LIFT_TICKS: u64 = 3 * Climber::TICKS_PER_SECOND as u64;
/// The player stands on what is this close below, in metres.
const STEP: f32 = 0.05;
/// Falling lower than this loses.
const LOWEST: f32 = -5.0;

/// The rules of the game.
pub struct Climber;

/// What the player can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Move {
    /// Off the ground.
    Jump,
}

/// Where the player walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Walk {
    /// -1 is left, 1 is right.
    X,
    /// -1 is away from the camera, 1 towards it. It does nothing in 2D.
    Z,
}

/// What the rules remember between ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Climb {
    /// Jumps so far.
    pub jumps: u32,
    /// Crates the player has touched, each counted every time.
    pub bumps: u32,
}

impl Game for Climber {
    type State = Climb;
    type Action = Move;
    type Axis = Walk;
    const ACTIONS: &'static [(&'static str, Move)] = &[("jump", Move::Jump)];
    const AXES: &'static [(&'static str, Walk)] = &[("x", Walk::X), ("z", Walk::Z)];

    fn check_scene(&self, scene: &Scene) -> Vec<Diagnostic> {
        let is_solid = |id| scene.entities.iter().any(|it| it.id == id && it.physics.is_some());
        let missing = [PLAYER, GOAL, LIFT].into_iter().filter(|id| !is_solid(*id));
        let found = missing.map(|id| {
            Diagnostic::new(
                "missing_entity",
                "entities",
                format!("there is no entity with id `{id}` and `physics`"),
                format!("Add an entity with \"id\": \"{id}\" and \"physics\"."),
            )
        });
        found.collect()
    }

    fn start(&self, _: &Scene) -> Climb {
        Climb::default()
    }

    fn step(&self, world: &mut World<Climb>, input: &Input<Self>) {
        let direction = Vec3::new(input.axis(Walk::X), 0.0, input.axis(Walk::Z));
        let walk = direction.clamp_length_max(1.0) * PLAYER_SPEED;
        let jumps = input.is_held(Move::Jump) && stands(world);
        if let Some(player) = world.bodies.get_mut(PLAYER) {
            // Gravity decides the height, unless the player jumps.
            let up = if jumps { JUMP_SPEED } else { player.velocity.y };
            player.velocity = Vec3::new(walk.x, up, walk.z);
        }
        if jumps {
            world.state.jumps = world.state.jumps.saturating_add(1);
            world.emit("jumped", PLAYER);
        }
        let goes_up = (world.tick() / LIFT_TICKS).is_multiple_of(2);
        if let Some(lift) = world.bodies.get_mut(LIFT) {
            lift.velocity.y = if goes_up { LIFT_SPEED } else { -LIFT_SPEED };
        }
        count_bumps(world);
    }

    fn status(&self, world: &World<Climb>) -> Status {
        let height = world.bodies.get(PLAYER).map_or(f32::MIN, |player| player.position.y);
        if world.touching(PLAYER).contains(&GOAL) {
            Status::Won
        } else if height < LOWEST {
            Status::Lost
        } else {
            Status::Playing
        }
    }
}

/// Whether the player has something under the feet and is not already going up from it.
fn stands(world: &World<Climb>) -> bool {
    let Some(player) = world.bodies.get(PLAYER) else { return false };
    let length = player.size.y / 2.0 + STEP;
    let down = Ray { from: player.position, direction: Vec3::NEG_Y, length };
    player.velocity.y < JUMP_SPEED / 2.0 && world.cast_ray(&down, PLAYER).is_some()
}

fn count_bumps(world: &mut World<Climb>) {
    let crates = world.ids_with_tag("crate");
    let bumped = |(one, other): &&(String, String)| {
        (one == PLAYER && crates.contains(other)) || (other == PLAYER && crates.contains(one))
    };
    let bumps = world.began_touching().iter().filter(bumped).count();
    world.state.bumps = world.state.bumps.saturating_add(u32::try_from(bumps).unwrap_or(u32::MAX));
}
