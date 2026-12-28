//! The rules of the game: what it remembers, what it needs from a scene and how it ends.
//!
//! What happens in each tick is in `scripts`, one file for each part of the game.

#![forbid(unsafe_code)]

mod controls;
mod scripts;

pub use controls::{Action, Axis};
use forja_core::{Game, Input, Status, World};
use forja_schema::{Diagnostic, Scene};
use serde::{Deserialize, Serialize};

/// The rules of the game.
pub struct Rules;

/// What the rules remember between ticks. Everything that changes goes here or in `World`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct State {
    /// Whether the game goes on. A script writes `Status::Won` or `Status::Lost` to end it.
    pub status: Status,
}

impl Game for Rules {
    type State = State;
    type Action = Action;
    type Axis = Axis;
    const ACTIONS: &'static [(&'static str, Action)] = controls::ACTIONS;
    const AXES: &'static [(&'static str, Axis)] = controls::AXES;

    /// One `Diagnostic` for each thing that the scripts need and the scene does not have.
    fn check_scene(&self, _scene: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }

    fn start(&self, _scene: &Scene) -> State {
        State { status: Status::Playing }
    }

    fn step(&self, world: &mut World<State>, input: &Input<Self>) {
        scripts::step(world, input);
    }

    fn status(&self, world: &World<State>) -> Status {
        world.state.status
    }
}
