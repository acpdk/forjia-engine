//! Smoke that fills rooms. It is part of the game, so every player sees the same, and the rules can
//! ask what it hides.
//!
//! Each smoke is made of cells of half a metre. They hold a fixed amount, and what is above it goes
//! to the ones beside, unless a wall is between them. So a smoke is round in the open, and in a
//! building it takes the shape of the rooms.

mod cloud;

use std::collections::BTreeMap;

use forja_physics::{Physics, Ray};
use forja_schema::{EntityPhysics, Motion, Shape, Smoke};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use self::cloud::{Cloud, GRID_METRES};
use crate::Body;

/// Most holes in the smoke at the same time; the oldest close first.
pub const MAX_SMOKE_HOLES: usize = 64;
/// Exponent of e at which almost nothing is seen, as in the fog.
const NEARLY_HIDDEN: f32 = 3.0;
/// Of a cell, how full it has to be to hide something, and to hide as much as it can.
const EDGE: (f32, f32) = (0.2, 0.8);
/// Metres between the points where a line looks at the smoke.
const LOOK: f32 = 0.125;
/// Of the size of a hole, the part without any smoke.
const CLEAR: f32 = 0.6;

/// A hole that opens in the smoke at once and closes little by little, such as the way of a bullet or
/// the place of an explosion.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SmokeHole {
    /// Where it starts.
    pub from: Vec3,
    /// Where it ends: the same place for an explosion.
    pub to: Vec3,
    /// Metres from the line between both to its edge.
    pub radius: f32,
    /// How long it takes to close.
    pub seconds: f32,
}

/// The smoke of one entity, to draw it.
#[derive(Clone, Debug)]
pub struct SmokeCloud {
    /// The lowest corner of its grid, in metres.
    pub corner: Vec3,
    /// Metres of a side of each place of its grid.
    pub side: f32,
    /// How many places it has along x, y and z.
    pub size: [usize; 3],
    /// How full each one is, from 0 to 255, first along x, then y and then z.
    pub amounts: Vec<u8>,
    /// Multiplies them: from 1 to 0 while it fades.
    pub strength: f32,
    /// Metres of it behind which almost nothing is seen.
    pub visibility: f32,
    /// Its colour.
    pub color: [f32; 3],
}

/// All the smoke of the world.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Smokes {
    clouds: BTreeMap<String, Cloud>,
    holes: Vec<OpenHole>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OpenHole {
    hole: SmokeHole,
    /// Seconds since it opened.
    age: f32,
}

impl Smokes {
    pub(crate) fn is_empty(&self) -> bool {
        self.clouds.is_empty() && self.holes.is_empty()
    }

    /// Ends `tick`, which lasts `seconds`, once everything has moved.
    pub(crate) fn advance(
        &mut self,
        (tick, seconds): (u64, f32),
        bodies: &BTreeMap<String, Body>,
        physics: Option<&Physics>,
    ) {
        self.clouds.retain(|id, cloud| {
            let smoke = bodies.get(id).and_then(|body| body.smoke.as_ref());
            smoke.is_some_and(|smoke| smoke.start == cloud.start)
        });
        for (id, body) in bodies {
            let Some(smoke) = &body.smoke else { continue };
            let Some(ticks) = tick.checked_sub(smoke.start) else { continue };
            let age = ticks as f32 * seconds;
            if age >= smoke.life {
                self.clouds.remove(id);
                continue;
            }
            let walls = |from: Vec3, to: Vec3| {
                let direction = to - from;
                let ray = Ray { from, direction, length: direction.length() };
                let passes = |other: &str| {
                    let physics = bodies.get(other).and_then(|it| Some((it.physics.as_ref()?, it)));
                    other == id || !physics.is_some_and(|(it, body)| stops_smoke(it, body.shape))
                };
                let hit = physics?.cast_ray(&ray, &passes)?;
                Some(hit.distance / ray.length)
            };
            let cloud = || Cloud::new(smoke.start, age);
            let cloud = self.clouds.entry(id.clone()).or_insert_with(cloud);
            cloud.advance(seconds, smoke, body.position, &walls);
            if cloud.has_ended(smoke) {
                self.clouds.remove(id);
            }
        }
        for open in &mut self.holes {
            open.age += seconds;
        }
        let has_smoke = !self.clouds.is_empty();
        self.holes.retain(|open| has_smoke && open.age < open.hole.seconds);
    }

    /// Without smoke there is nothing to open.
    pub(crate) fn pierce(&mut self, hole: SmokeHole) {
        let SmokeHole { from, to, radius, seconds } = hole;
        let is_right = from.is_finite() && to.is_finite() && radius > 0.0 && seconds > 0.0;
        if self.clouds.is_empty() || !is_right {
            return;
        }
        if self.holes.len() >= MAX_SMOKE_HOLES {
            self.holes.remove(0);
        }
        self.holes.push(OpenHole { hole, age: 0.0 });
    }

    /// The holes with the radius that they have now.
    pub(crate) fn holes(&self) -> impl Iterator<Item = SmokeHole> {
        self.holes.iter().map(|OpenHole { hole, age }| {
            let part = age / hole.seconds;
            SmokeHole { radius: hole.radius * (1.0 - part * part), ..*hole }
        })
    }

    /// Those that hide something, with their settings.
    fn seen<'a>(
        &'a self,
        bodies: &'a BTreeMap<String, Body>,
    ) -> impl Iterator<Item = (&'a Cloud, &'a Smoke)> {
        let smoke_of = |id| bodies.get(id).and_then(|body: &Body| body.smoke.as_ref());
        self.clouds.iter().filter_map(move |(id, cloud)| Some((cloud, smoke_of(id)?)))
    }

    pub(crate) fn pictures<'a>(
        &'a self,
        bodies: &'a BTreeMap<String, Body>,
    ) -> impl Iterator<Item = SmokeCloud> + 'a {
        self.seen(bodies).filter_map(|(cloud, smoke)| {
            let grid = cloud.grid()?;
            Some(SmokeCloud {
                corner: grid.corner,
                side: GRID_METRES,
                size: grid.size,
                amounts: grid.amounts,
                strength: cloud.strength(smoke),
                visibility: smoke.visibility,
                color: smoke.color,
            })
        })
    }

    /// The share of what is at `to` that is seen from `from`.
    pub(crate) fn seen_through(
        &self,
        (from, to): (Vec3, Vec3),
        bodies: &BTreeMap<String, Body>,
    ) -> f32 {
        let holes: Vec<SmokeHole> = self.holes().collect();
        let mut hidden = 0.0;
        for (cloud, smoke) in self.seen(bodies) {
            let Some((start, end)) = cloud.bounds().and_then(|it| crossed((from, to), it)) else {
                continue;
            };
            let length = start.distance(end);
            let points = (length / LOOK).ceil().max(1.0);
            let strength = cloud.strength(smoke);
            let mut sum = 0.0;
            for index in 0..points as u32 {
                let point = start.lerp(end, (index as f32 + 0.5) / points);
                sum += thickness(cloud.amount_at(point) * strength) * outside(&holes, point);
            }
            hidden += sum * (length / points) / smoke.visibility;
        }
        // The same on every system, unlike that of `f32`.
        Vec3::splat(-hidden * NEARLY_HIDDEN).exp().x
    }

    /// How thick the smoke is at `point`, from 0 to 1.
    pub(crate) fn at(&self, point: Vec3, bodies: &BTreeMap<String, Body>) -> f32 {
        let holes: Vec<SmokeHole> = self.holes().collect();
        let thick = |(cloud, smoke): (&Cloud, &Smoke)| {
            thickness(cloud.amount_at(point) * cloud.strength(smoke))
        };
        self.seen(bodies).map(thick).fold(0.0, f32::max) * outside(&holes, point)
    }
}

/// People pass through smoke, and nobody should be found by the hole that they leave in it, so a
/// `kinematic` thing that is not a box does not stop it.
fn stops_smoke(physics: &EntityPhysics, shape: Shape) -> bool {
    match physics.motion {
        Motion::Fixed => !physics.sensor,
        Motion::Kinematic => !physics.sensor && shape == Shape::Box,
        Motion::Dynamic | Motion::Character => false,
    }
}

/// How much a place hides, from 0 to 1. The shader does the same, with some noise.
fn thickness(amount: f32) -> f32 {
    smooth(EDGE, amount)
}

/// The share of the smoke at `point` that no hole takes away.
fn outside(holes: &[SmokeHole], point: Vec3) -> f32 {
    let left = holes.iter().map(|hole| {
        let way = hole.to - hole.from;
        let along = (point - hole.from).dot(way) / way.length_squared().max(f32::MIN_POSITIVE);
        let nearest = hole.from + way * along.clamp(0.0, 1.0);
        smooth((hole.radius * CLEAR, hole.radius), nearest.distance(point))
    });
    left.fold(1.0, f32::min)
}

/// From 0 to 1 between two numbers, without corners.
fn smooth((low, high): (f32, f32), at: f32) -> f32 {
    let part = ((at - low) / (high - low)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// The part of a line inside a box.
fn crossed((from, to): (Vec3, Vec3), (low, high): (Vec3, Vec3)) -> Option<(Vec3, Vec3)> {
    let way = to - from;
    let (mut start, mut end) = (0.0_f32, 1.0_f32);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        let [from, way, low, high] = [from, way, low, high].map(|it| it.dot(axis));
        if way == 0.0 {
            if !(low..=high).contains(&from) {
                return None;
            }
        } else {
            let sides = [(low - from) / way, (high - from) / way];
            let [one, other] = sides;
            (start, end) = (start.max(one.min(other)), end.min(one.max(other)));
        }
    }
    (start < end).then(|| (from + way * start, from + way * end))
}

#[cfg(test)]
#[path = "smoke_tests.rs"]
mod tests;
