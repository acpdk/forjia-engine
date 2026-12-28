//! What a character reaches in a straight line, tried with the `Walker` that moves it. `super` is
//! `flat` or `full`, as in `engine.rs`.

use std::cell::Cell;

use glam::Vec3;

use super::rapier::Real;
use super::walker::{Walker, flat};

/// The share of a stride that does not count as distance.
pub(crate) const CLOSE: Real = 0.05;

pub(crate) struct Strides<'a> {
    pub(crate) walker: &'a Walker<'a>,
    /// Longest stride: half of the width of the character.
    pub(crate) side: Real,
    /// From how high it may fall.
    drop: Real,
    /// What it tried until now, each one worth about 3 microseconds.
    tries: Cell<usize>,
}

/// Where a stride ends.
#[derive(Clone, Copy)]
pub(crate) struct Stride {
    pub(crate) to: Vec3,
    /// Whether it fell there.
    pub(crate) fell: bool,
}

impl<'a> Strides<'a> {
    pub(crate) fn new(walker: &'a Walker<'a>, width: Real, drop: Real) -> Self {
        Self { walker, side: width / 2.0, drop, tries: Cell::new(0) }
    }

    pub(crate) fn tries(&self) -> usize {
        self.tries.get()
    }

    fn stepped(&self, from: Vec3, wanted: Vec3) -> (Vec3, bool) {
        // Over the ground it looks for steps and for what is under the feet too.
        let cost = if self.walker.up().is_some() { 4 } else { 1 };
        self.tries.set(self.tries.get().saturating_add(cost));
        self.walker.stepped(from, wanted)
    }

    /// Without what goes up or down, which the ground decides.
    pub(crate) fn level(&self, movement: Vec3) -> Vec3 {
        self.walker.up().map_or(movement, |up| flat(movement, up))
    }

    /// Goes `wanted` in a straight line, or as far as the walls let it, and falls when it may.
    /// Nothing when it would fall and may not.
    pub(crate) fn go(&self, at: Vec3, wanted: Vec3) -> Option<Stride> {
        const TRIES: usize = 3;
        let mut to = at;
        for _ in 0..TRIES {
            let missing = self.level(at + wanted - to);
            if missing.length() < self.side * CLOSE {
                break;
            }
            let before = to;
            let (next, climbs) = self.stepped(to, missing);
            if self.walker.up().is_none() || (!climbs && self.is_level_between(to, next)) {
                to = next;
            } else {
                let stride = self.go_with_care(to, missing)?;
                if stride.fell {
                    return Some(stride);
                }
                to = stride.to;
            }
            if self.level(to - before).length() < self.side * CLOSE {
                break;
            }
        }
        Some(Stride { to, fell: false })
    }

    /// Whether there is flat ground all the way, so that short steps would end at the same place.
    fn is_level_between(&self, from: Vec3, to: Vec3) -> bool {
        const PARTS: u8 = 4;
        (1..=PARTS).all(|part| {
            let at = from.lerp(to, Real::from(part) / Real::from(PARTS));
            self.walker.is_level_at(at) && self.level(to - from).distance(to - from) < 1e-3
        })
    }

    /// In steps about as short as those of the game, because a long one climbs more and goes over
    /// holes. It keeps a part of its width from every edge that it does not fall from.
    fn go_with_care(&self, from: Vec3, wanted: Vec3) -> Option<Stride> {
        const SHORT: Real = 0.025;
        let short = SHORT.min(self.side / 4.0);
        let direction = wanted.normalize_or_zero();
        let mut to = from;
        let mut left = wanted.length();
        let mut was_safe = self.walker.is_safe_at(from, self.side);
        let mut is_at_an_edge = false;
        // It has to go on until it falls: half of its width is still on the ground after the edge.
        while left > short * CLOSE || (is_at_an_edge && left > -self.side) {
            let step = if is_at_an_edge { short } else { left.min(short) };
            let (next, _) = self.stepped(to, direction * step);
            left -= step;
            // It may lose half of each step along a wall, but not more.
            if (next - to).dot(direction) < step / 2.0 {
                break;
            }
            to = next;
            if self.walker.ground(to).is_none() {
                let to = self.walker.lowered(to, self.drop).filter(|_| self.drop > 0.0)?;
                return Some(Stride { to, fell: true });
            }
            let is_safe = self.walker.is_safe_at(to, self.side);
            if (is_at_an_edge && is_safe) || (was_safe && !is_safe && self.drop <= 0.0) {
                return None;
            }
            is_at_an_edge |= was_safe && !is_safe;
            was_safe |= is_safe;
        }
        (!is_at_an_edge).then_some(Stride { to, fell: false })
    }

    /// Where it ends over or under `to`, by going in a straight line without falling. It gives up
    /// after `most` tries.
    pub(crate) fn straight_to(&self, from: Vec3, to: Vec3, most: usize) -> Option<Vec3> {
        let mut at = from;
        while self.tries() < most {
            let missing = self.level(to - at);
            if missing.length() < self.side * CLOSE {
                return Some(at);
            }
            let step = missing.clamp_length_max(self.side);
            let stride = self.go(at, step)?;
            if stride.fell || self.level(stride.to - at - step).length() > self.side * CLOSE {
                return None;
            }
            at = stride.to;
        }
        None
    }
}
