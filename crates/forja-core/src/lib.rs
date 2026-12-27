//! Deterministic simulation: the same scene and inputs always give the same game.
//!
//! Rules of a game run once per tick and only through [`World`]. They never read the clock, files
//! or the screen, so a game can be repeated, compared tick by tick and tested without a window.

mod simulation;
mod world;

pub use glam::Vec3;
pub use simulation::{
    Actions, Divergence, Game, Simulation, Status, action_names, first_divergence,
};
pub use world::{Body, Event, HashError, MAX_EVENTS, World};

/// Ticks in one second of game time.
pub const TICKS_PER_SECOND: u32 = 60;
/// Game time of one tick, in seconds.
pub const TICK_SECONDS: f32 = 1.0 / 60.0;
