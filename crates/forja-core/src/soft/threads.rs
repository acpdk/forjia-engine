//! Points joined by threads, moved as in "Small Steps in Physics Simulation" (Macklin and others,
//! 2019): many short steps, each of which corrects every thread once.

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use super::solids::Solids;

/// Most steps of one tick, for games with very long ones.
const MAX_STEPS: f32 = 64.0;
/// Fastest a point goes, in metres per second.
const MAX_SPEED: f32 = 60.0;
/// The share of its length that a point may be farther from what holds it.
const SLACK: f32 = 1.02;
/// The share of its speed that a point loses in a second.
const LOST: f32 = 0.6;

/// Where something is and how it is turned.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Place {
    pub(super) position: Vec3,
    pub(super) rotation: Quat,
}

/// The points, which are all that changes.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Threads {
    /// In metres.
    pub(super) points: Vec<Vec3>,
    /// Metres per second.
    pub(super) speeds: Vec<Vec3>,
}

/// A thread between two points.
#[derive(Clone, Copy, Debug)]
pub(super) struct Thread {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) length: f32,
    /// How strongly it comes back to its length, as the acceleration for each metre; without end for
    /// one that does not stretch.
    pub(super) strength: f32,
}

/// What holds a point.
#[derive(Clone, Copy, Debug)]
pub(super) enum Hold {
    /// It is always here, seen from its entity.
    At(Vec3),
    /// It is this far at most from another point, which goes before it.
    Near { point: usize, length: f32 },
}

/// What joins the points and moves them in a tick.
pub(super) struct Rules<'a> {
    pub(super) threads: &'a [Thread],
    /// One for each point.
    pub(super) holds: &'a [Hold],
    /// The acceleration of each point.
    pub(super) pushes: &'a [Vec3],
    /// Where the entity was, and where it is.
    pub(super) way: (Place, Place),
    pub(super) seconds: f32,
    /// Longest step, in seconds. Longer ones let the threads stretch.
    pub(super) step: f32,
    pub(super) solids: &'a Solids,
}

impl Place {
    pub(super) fn is_finite(&self) -> bool {
        self.position.is_finite() && self.rotation.is_finite()
    }

    /// Where a point seen from here is.
    pub(super) fn point(&self, at: Vec3) -> Vec3 {
        self.position + self.rotation * at
    }

    pub(super) fn mix(&self, to: &Self, part: f32) -> Self {
        let position = self.position.lerp(to.position, part);
        Self { position, rotation: self.rotation.slerp(to.rotation, part) }
    }
}

impl Threads {
    pub(super) fn at_rest(points: Vec<Vec3>) -> Self {
        let speeds = vec![Vec3::ZERO; points.len()];
        Self { points, speeds }
    }

    /// A ball around the points, as its middle and its radius.
    pub(super) fn ball(&self) -> (Vec3, f32) {
        let Some(first) = self.points.first().copied() else { return (Vec3::ZERO, 0.0) };
        let low = self.points.iter().copied().fold(first, Vec3::min);
        let high = self.points.iter().copied().fold(first, Vec3::max);
        (low.midpoint(high), low.distance(high) / 2.0)
    }

    pub(super) fn fastest(&self) -> f32 {
        self.speeds.iter().map(|it| it.length()).fold(0.0, f32::max)
    }

    /// Takes everything from beside one place to beside another.
    pub(super) fn carry(&mut self, from: &Place, to: &Place) {
        let turn = (to.rotation * from.rotation.conjugate()).normalize();
        for point in &mut self.points {
            *point = to.position + turn * (*point - from.position);
        }
        for speed in &mut self.speeds {
            *speed = turn * *speed;
        }
    }

    /// Moves everything. `shape` corrects the points in each step, after the threads: it gets where
    /// the entity is, and how long the step is.
    pub(super) fn advance(&mut self, rules: &Rules<'_>, shape: impl Fn(&mut [Vec3], &Place, f32)) {
        let steps = (rules.seconds / rules.step).ceil().clamp(1.0, MAX_STEPS);
        let seconds = rules.seconds / steps;
        let kept = 1.0 - (LOST * seconds).min(1.0);
        let mut before = self.points.clone();
        for step in 1..=steps as u32 {
            let (from, to) = &rules.way;
            let place = from.mix(to, step as f32 / steps);
            before.copy_from_slice(&self.points);
            let moved = self.points.iter_mut().zip(&mut self.speeds).zip(rules.pushes);
            for ((point, speed), push) in moved {
                *speed = (*speed * kept + *push * seconds).clamp_length_max(MAX_SPEED);
                *point += *speed * seconds;
            }
            self.hold(rules.holds, &place);
            for thread in rules.threads {
                self.pull(thread, rules.holds, seconds);
            }
            shape(&mut self.points, &place, seconds);
            for (point, before) in self.points.iter_mut().zip(&before) {
                *point = rules.solids.push(*before, *point, seconds);
            }
            self.hold(rules.holds, &place);
            for ((speed, point), before) in self.speeds.iter_mut().zip(&self.points).zip(&before) {
                *speed = (*point - *before) / seconds;
            }
        }
    }

    /// Puts what is held in its place, and what is too far from it, nearer.
    fn hold(&mut self, holds: &[Hold], place: &Place) {
        for (index, hold) in holds.iter().enumerate() {
            let found = match *hold {
                Hold::At(at) => Some(place.point(at)),
                Hold::Near { point, length } => {
                    let from = self.points.get(point).copied();
                    from.zip(self.points.get(index).copied())
                        .map(|(from, at)| from + (at - from).clamp_length_max(length * SLACK))
                }
            };
            if let Some((point, found)) = self.points.get_mut(index).zip(found) {
                *point = found;
            }
        }
    }

    fn pull(&mut self, thread: &Thread, holds: &[Hold], seconds: f32) {
        let Thread { from, to, length, strength } = *thread;
        let weight = |index: usize| match holds.get(index) {
            Some(Hold::At(_)) => 0.0,
            _ => 1.0,
        };
        let (light, heavy) = (weight(from), weight(to));
        let softness = (strength * seconds * seconds).recip();
        let Ok([a, b]) = self.points.get_disjoint_mut([from, to]) else { return };
        let way = *b - *a;
        let now = way.length();
        let shared = light + heavy + softness;
        if now <= f32::MIN_POSITIVE || light + heavy == 0.0 {
            return;
        }
        let step = way * ((now - length) / (now * shared));
        *a += step * light;
        *b -= step * heavy;
    }
}

/// The largest share by which one of the threads that should not stretch is longer than it should.
pub(super) fn stretch(threads: &[Thread], points: &[Vec3]) -> f32 {
    let longer = threads.iter().filter(|it| it.strength.is_infinite()).filter_map(|it| {
        let way = *points.get(it.to)? - *points.get(it.from)?;
        Some(way.length() / it.length - 1.0)
    });
    longer.fold(0.0, f32::max)
}
