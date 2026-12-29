//! Escape from the keep: take the key, open the gate and reach the exit before the health runs out.
//! Each file of this folder is one part of the rules. They run in the order of `Keep::step`.

pub mod combat;
pub mod doors;
pub mod effects;
pub mod guards;
pub mod hazards;
pub mod items;
pub mod player;

use forja_core::{Game, Input, Status, World};
use forja_schema::{Diagnostic, Scene};
use serde::{Deserialize, Serialize};

pub const PLAYER: &str = "player";
pub const MAX_HEALTH: f64 = 100.0;

/// The rules of the game.
pub struct Keep;

/// What the player can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    /// Hits every guard in reach, once each half second.
    Strike,
    /// Holds the shield, which stops most of a hit and makes the player slow.
    Block,
}

/// What the rules remember between ticks.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct State {
    pub escaped: bool,
    pub keys: u32,
    pub gold: u32,
    /// Ticks of poison left.
    pub poison: u32,
    /// Ticks in which the player is slowed down by water.
    pub wet: u32,
    /// Ticks until the player can strike again.
    pub strike_wait: u32,
    /// Ticks since the last hit; the health comes back after a while without any.
    pub calm: u32,
    /// How much of a hit the armour stops, from 0 to 1.
    pub armour: f64,
    /// How alert the keep is. Guards run when it is 3 or more.
    pub alarm: u32,
}

impl Game for Keep {
    type State = State;
    type Action = Action;
    type Axis = ();
    const ACTIONS: &'static [(&'static str, Action)] = &[
        ("left", Action::Left),
        ("right", Action::Right),
        ("up", Action::Up),
        ("down", Action::Down),
        ("strike", Action::Strike),
        ("block", Action::Block),
    ];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn start(&self, _: &Scene) -> State {
        State::default()
    }

    fn step(&self, world: &mut World<State>, input: &Input<Self>) {
        effects::pass(world);
        player::walk(world, input);
        guards::act(world);
        combat::strike(world, input);
        combat::guards_hit(world, input);
        hazards::touch(world);
        items::take(world);
        doors::open(world);
        doors::leave(world);
    }

    fn status(&self, world: &World<State>) -> Status {
        if world.state.escaped {
            Status::Won
        } else if health(world, PLAYER) <= 0.0 {
            Status::Lost
        } else {
            Status::Playing
        }
    }
}

/// The value `health` of an entity; 0 when it has none or is gone.
pub fn health(world: &World<State>, id: &str) -> f64 {
    world.bodies.get(id).and_then(|body| body.number("health")).unwrap_or(0.0)
}

/// Adds to the health of an entity, or takes from it, between 0 and the most that it can have.
#[track_caller]
pub fn change_health(world: &mut World<State>, id: &str, by: f64) {
    if let Some(body) = world.bodies.get_mut(id) {
        let most = body.number("most_health").unwrap_or(MAX_HEALTH);
        let now = body.number("health").unwrap_or(0.0);
        body.set("health", (now + by).clamp(0.0, most));
    }
}

/// Whether two entities share space.
pub fn touches(world: &World<State>, one: &str, other: &str) -> bool {
    let (one, other) = (world.bodies.get(one), world.bodies.get(other));
    one.zip(other).is_some_and(|(one, other)| one.overlaps(other))
}
