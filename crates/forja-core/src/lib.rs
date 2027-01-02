//! Deterministic simulation: the same scene and inputs always give the same game.
//!
//! Rules of a game run once per tick and only through [`World`]. They never read the clock, files
//! or the screen, so a game can be repeated, compared tick by tick and tested without a window.

#![forbid(unsafe_code)]

mod breaking;
mod grid;
mod levels;
mod looks;
mod menu;
mod pools;
mod puppets;
mod regions;
mod ripples;
mod save;
mod share;
mod simulation;
mod smoke;
mod soft;
mod tiles;
mod trails;
mod world;

pub use forja_physics::{Ground, Ray, RayHit};
pub use forja_pieces::{Cut, Piece};
pub use glam::{EulerRot, Quat, Vec3};
pub use grid::{Grid, MAX_GRID_CELLS};
pub use levels::Levels;
pub use menu::{MenuChoice, MenuControls};
pub use pools::{PoolPoint, PoolView};
pub use puppets::BonePlace;
pub use ripples::Ripple;
pub use save::SaveError;
pub use share::Surroundings;
pub use simulation::{
    Divergence, Game, Input, LEVEL_ENTERED, MAX_PLAYERS, MAX_PLAYERS_APART, Replay, Simulation,
    Status, View, controls_of, first_difference, first_divergence,
};
pub use smoke::{MAX_SMOKE_HOLES, SmokeCloud, SmokeHole};
pub use soft::{SoftReport, SoftThing};
pub use trails::Past;
pub use world::{Body, Event, HashError, MAX_EVENTS, World};

/// Fastest simulation a game may ask for.
pub const MAX_TICKS_PER_SECOND: u32 = 1_000;
