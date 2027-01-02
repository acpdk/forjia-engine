//! Games whose players are far apart: each one only has what is near them.

use std::time::Duration;

use forja_core::{Body, Vec3};
use forja_schema::Motion as Moves;

mod client;
mod heard;
#[cfg(test)]
mod mesh_tests;
mod messages;
mod motion;
mod records;
mod server;
#[cfg(test)]
mod tests;
mod viewer;
mod zones;

pub use client::ApartClient;
pub use server::ApartServer;

/// Who goes this many times farther than where they saw something no longer has it.
const LEAVES_AT: f32 = 1.25;

/// A client may be wrong by this much about what is beside it, in metres, and by as much again for every
/// [`FAR`] metres more. What it shows slides to its place, so nobody sees it.
const ERROR: f32 = 0.02;
const FAR: f32 = 10.0;

/// What only the rules of one computer say is believed for this long.
const BELIEVED: Duration = Duration::from_millis(500);

/// A server that says nothing to the others for this long is gone, and they take its zone.
const GONE: Duration = Duration::from_secs(1);
/// A client that hears nothing of its server for this long looks for another. By then somebody has the zone.
const SILENCE_OF_A_SERVER: Duration = Duration::from_millis(1_500);

fn allowed_error(far: f32) -> f32 {
    ERROR * (1.0 + far / FAR)
}

/// Whether the client takes it from its own scene, because nothing but the rules moves it.
fn is_scenery(body: &Body) -> bool {
    body.physics.as_ref().is_none_or(|physics| physics.motion == Moves::Fixed)
}

/// How far from `place` the nearest of the thing may be.
fn distance(body: &Body, place: Vec3) -> f32 {
    (body.position.distance(place) - body.size.length() / 2.0).max(0.0)
}
