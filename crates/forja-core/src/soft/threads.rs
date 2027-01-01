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
        let pulls = pulls_of(rules, seconds, self.points.len());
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
            for pull in &pulls {
                self.pull(pull);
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
            let (from, longest) = match *hold {
                Hold::At(at) => (Some(place.point(at)), 0.0),
                Hold::Near { point, length } => (self.points.get(point).copied(), length * SLACK),
            };
            let (Some(from), Some(point)) = (from, self.points.get_mut(index)) else { continue };
            *point = match hold {
                Hold::At(_) => from,
                Hold::Near { .. } => from + (*point - from).clamp_length_max(longest),
            };
        }
    }

    fn pull(&mut self, pull: &Pull) {
        let Ok([a, b]) = self.points.get_disjoint_mut([pull.from, pull.to]) else { return };
        let way = *b - *a;
        let now = way.length();
        if now <= f32::MIN_POSITIVE {
            return;
        }
        let step = way * ((now - pull.length) / (now * pull.shared));
        *a += step * pull.light;
        *b -= step * pull.heavy;
    }
}

/// What a thread does in every step of a tick.
#[derive(Clone, Default)]
struct Pull {
    from: usize,
    to: usize,
    length: f32,
    /// How much each end gives way: nothing if it is held.
    light: f32,
    heavy: f32,
    /// Both, and how soft the thread is.
    shared: f32,
}

/// The threads in an order that gives the same bits as their own, but where those that follow each other
/// rarely share a point, so that the processor corrects several at once instead of waiting for
/// each. Each thread goes after all those before it that share a point with it.
fn pulls_of(rules: &Rules<'_>, seconds: f32, count: usize) -> Vec<Pull> {
    let weight = |index: usize| match rules.holds.get(index) {
        Some(Hold::At(_)) => 0.0,
        _ => 1.0,
    };
    let mut turns = vec![0_u32; count];
    let turn_and_pull = |thread: &Thread| {
        let Thread { from, to, length, strength } = *thread;
        let (light, heavy) = (weight(from), weight(to));
        if light + heavy == 0.0 {
            return None;
        }
        let softness = (strength * seconds * seconds).recip();
        let [a, b] = turns.get_disjoint_mut([from, to]).ok()?;
        let turn = (*a).max(*b).saturating_add(1);
        (*a, *b) = (turn, turn);
        Some((turn, Pull { from, to, length, light, heavy, shared: light + heavy + softness }))
    };
    let pulls: Vec<(u32, Pull)> = rules.threads.iter().filter_map(turn_and_pull).collect();
    // How many go before those of each turn, to put each one in its place at once.
    let last = turns.iter().copied().max().unwrap_or_default() as usize;
    let mut starts = vec![0_usize; last.saturating_add(2)];
    for (turn, _) in &pulls {
        if let Some(count) = starts.get_mut((*turn as usize).saturating_add(1)) {
            *count = count.saturating_add(1);
        }
    }
    let mut before = 0_usize;
    for start in &mut starts {
        before = before.saturating_add(*start);
        *start = before;
    }
    let mut sorted = vec![Pull::default(); pulls.len()];
    for (turn, pull) in pulls {
        let Some(place) = starts.get_mut(turn as usize) else { continue };
        if let Some(free) = sorted.get_mut(*place) {
            *free = pull;
        }
        *place = place.saturating_add(1);
    }
    sorted
}

/// The largest share by which one of the threads that should not stretch is longer than it should.
pub(super) fn stretch(threads: &[Thread], points: &[Vec3]) -> f32 {
    let longer = threads.iter().filter(|it| it.strength.is_infinite()).filter_map(|it| {
        let way = *points.get(it.to)? - *points.get(it.from)?;
        Some(way.length() / it.length - 1.0)
    });
    longer.fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_in_turns_give_the_same_bits_as_one_after_another() {
        const COLUMNS: usize = 7;
        let points: Vec<Vec3> = (0..COLUMNS * COLUMNS)
            .map(|at| Vec3::new((at % COLUMNS) as f32, (at / COLUMNS) as f32, (at * at % 5) as f32))
            .collect();
        let to = |from: usize, away: usize, strength| {
            let to = from + away;
            (to < points.len()).then_some(Thread { from, to, length: 0.9, strength })
        };
        let of = |from| [to(from, 1, f32::INFINITY), to(from, COLUMNS, 900.0)];
        let threads: Vec<Thread> = (0..points.len()).flat_map(of).flatten().collect();
        let mut holds = vec![Hold::Near { point: 0, length: 90.0 }; points.len()];
        holds[..2].fill(Hold::At(Vec3::ZERO));
        let place = Place { position: Vec3::ZERO, rotation: Quat::IDENTITY };
        let solids = Solids::none();
        let rules = |threads| Rules {
            threads,
            holds: &holds,
            pushes: &[],
            way: (place, place),
            seconds: 0.01,
            step: 0.01,
            solids: &solids,
        };
        let mut in_turns = Threads::at_rest(points.clone());
        for pull in pulls_of(&rules(&threads), 0.01, points.len()) {
            in_turns.pull(&pull);
        }
        let mut in_order = Threads::at_rest(points.clone());
        for thread in threads.chunks(1) {
            for pull in pulls_of(&rules(thread), 0.01, points.len()) {
                in_order.pull(&pull);
            }
        }
        assert_ne!(in_turns.points, points);
        let bits = |it: &Threads| -> Vec<[u32; 3]> {
            it.points.iter().map(|at| at.to_array().map(f32::to_bits)).collect()
        };
        assert_eq!(bits(&in_turns), bits(&in_order));
    }
}
