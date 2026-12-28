//! Finds the way of a character by trying steps with the same `Walker` that moves it, so that it can
//! walk everything that it finds. `super` is `flat` or `full`, as in `engine.rs`.
//!
//! The search is A* over a grid that starts at the feet of the character. It keeps nothing, so a
//! door that opens or a saved game change nothing here.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap};

use glam::Vec3;

use super::axes;
use super::rapier::Real;
use super::strides::{CLOSE, Stride, Strides};
use super::walker::Walker;
use crate::{Path, Trip};

/// Most places that one search looks at. They are enough for 30 metres around a person in an open
/// field.
const MAX_PLACES: usize = 30_000;
/// Most that one search tries, as [`Strides::tries`] counts it: about a tenth of a second.
const MAX_TRIES: usize = 32_000;

/// A square of the grid, and how high it is in heights of the character: a bridge and what is under
/// it are two places.
type Cell = [i32; 4];

pub(crate) struct Search<'a> {
    strides: Strides<'a>,
    trip: Trip,
    /// The directions of the grid, each one as long as a cell.
    sides: Vec<Vec3>,
    /// Full height of the character; nothing without gravity.
    height: Option<Real>,
    start: Vec3,
}

/// Somewhere that the character can be.
struct Place {
    at: Vec3,
    /// How far it walked until here.
    walked: Real,
    /// The one before, by its number.
    from: Option<usize>,
    /// Whether it fell here from the one before.
    fell: bool,
}

/// A place to look at, the one with the shortest way first.
struct Next {
    length: Real,
    place: usize,
}

impl Ord for Next {
    fn cmp(&self, other: &Self) -> Ordering {
        // The last one found wins a draw: it is further on the way.
        other.length.total_cmp(&self.length).then_with(|| self.place.cmp(&other.place))
    }
}

impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Next {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Next {}

impl<'a> Search<'a> {
    /// `width` is the one of the character. Nothing when it is in the air.
    pub(crate) fn new(walker: &'a Walker<'a>, from: Vec3, width: Real, trip: Trip) -> Option<Self> {
        let height = walker.up().map(|_| walker.half_height() * 2.0);
        let start = match height {
            Some(height) => walker.lowered(from, trip.drop.max(height))?,
            None => from,
        };
        // Half of the width, so that a door a little wider than the character has a cell inside.
        let side = width / 2.0;
        let sides = axes(walker.up()).into_iter().map(|axis| axis * side).collect();
        let strides = Strides::new(walker, width, trip.drop);
        Some(Self { strides, trip, sides, height, start })
    }

    pub(crate) fn find(&self) -> Path {
        // Often nothing is in the way.
        let missing = self.strides.level(self.trip.to - self.start);
        let target = self.trip.to - missing.clamp_length_max(self.trip.near * 0.99);
        if self.left(self.start) <= self.trip.farthest
            && let Some(end) = self.strides.straight_to(self.start, target, MAX_TRIES)
            && self.is_beside(end)
        {
            let points = if end == self.start { Vec::new() } else { vec![end] };
            return Path { points, arrives: true, gave_up: false };
        }
        let mut places = vec![Place { at: self.start, walked: 0.0, from: None, fell: false }];
        let mut known = BTreeMap::from([(self.cell_of(self.start), 0)]);
        let mut next = BinaryHeap::from([Next { length: 0.0, place: 0 }]);
        let mut nearest = 0;
        let ways = self.ways();
        while self.strides.tries() < MAX_TRIES
            && let Some(Next { place, .. }) = next.pop()
        {
            let Some(Place { at, walked, .. }) = places.get(place) else { break };
            let (at, walked) = (*at, *walked);
            // A shorter way to the same cell was found after this one.
            if known.get(&self.cell_of(at)) != Some(&place) {
                continue;
            }
            if places.get(nearest).is_some_and(|it| self.left(at) < self.left(it.at)) {
                nearest = place;
            }
            if let Some(end) = self.end_from(at) {
                let last = places.len();
                places.push(Place { at: end, walked, from: Some(place), fell: false });
                return Path {
                    points: self.straight(&places, last),
                    arrives: true,
                    gave_up: false,
                };
            }
            let is_open = self.strides.walker.is_open(at, self.strides.side * 1.5);
            for way in &ways {
                let is_shorter = |cell: Cell, walked: Real| {
                    let old = known.get(&cell).and_then(|old| places.get(*old));
                    old.is_none_or(|old| walked < old.walked - self.strides.side * CLOSE)
                };
                // Most cells around are known already, and to try a step is what costs.
                let middle = self.middle_of(at) + *way;
                if !is_shorter(self.cell_of(middle), walked + middle.distance(at)) {
                    continue;
                }
                let wanted = self.strides.level(middle - at);
                let quick = Some(Stride { to: at + wanted, fell: false });
                let quick = quick.filter(|it| is_open && self.strides.walker.is_level_at(it.to));
                let Some(Stride { to, fell }) = quick.or_else(|| self.strides.go(at, wanted))
                else {
                    continue;
                };
                let walked = walked + to.distance(at);
                let cell = self.cell_of(to);
                let is_shorter = is_shorter(cell, walked);
                let is_near = to.distance(self.start) <= self.trip.farthest;
                if is_shorter && is_near && places.len() < MAX_PLACES {
                    known.insert(cell, places.len());
                    next.push(Next {
                        length: self.length_through(to, walked),
                        place: places.len(),
                    });
                    places.push(Place { at: to, walked, from: Some(place), fell });
                }
            }
        }
        let gave_up = !next.is_empty() || places.len() >= MAX_PLACES;
        Path { points: self.straight(&places, nearest), arrives: false, gave_up }
    }

    /// How long the whole way through `at` may be. It counts what is left as a little longer than
    /// it is, which looks at far fewer places, and the way is at most that much longer.
    fn length_through(&self, at: Vec3, walked: Real) -> Real {
        const HURRY: Real = 1.2;
        walked + self.left(at) * HURRY
    }

    /// Metres that are left at least.
    fn left(&self, at: Vec3) -> Real {
        at.distance(self.trip.to)
    }

    /// Every way to another cell, also the slanted ones.
    fn ways(&self) -> Vec<Vec3> {
        let mut ways = vec![Vec3::ZERO];
        for side in &self.sides {
            ways = ways.iter().flat_map(|way| [*way, *way + *side, *way - *side]).collect();
        }
        ways.retain(|way| *way != Vec3::ZERO);
        ways
    }

    fn cell_of(&self, at: Vec3) -> Cell {
        let mut cell = [0; 4];
        let from_start = at - self.start;
        let area = self.strides.side * self.strides.side;
        let along = self.sides.iter().map(|side| from_start.dot(*side) / area);
        let height = self.strides.walker.up().zip(self.height);
        let height = height.map(|(up, height)| from_start.dot(up) / height);
        for (place, number) in cell.iter_mut().zip(along.chain(height)) {
            #[allow(
                clippy::cast_possible_truncation,
                reason = "a level is smaller, and it saturates"
            )]
            let number = number.round() as i32;
            *place = number;
        }
        cell
    }

    /// The middle of its cell, as high as `at`.
    fn middle_of(&self, at: Vec3) -> Vec3 {
        let offset = self.sides.iter().map(|side| {
            let along = (at - self.start).dot(*side) / (self.strides.side * self.strides.side);
            *side * (along.round() - along)
        });
        at + offset.sum::<Vec3>()
    }

    /// The end of the trip, when it is beside `at`.
    fn end_from(&self, at: Vec3) -> Option<Vec3> {
        if !self.is_beside(at) {
            return None;
        }
        let left = self.strides.level(self.trip.to - at);
        if left.length() <= self.trip.near {
            return Some(at);
        }
        if left.length() > self.strides.side * 1.5 {
            return None;
        }
        let end = self.strides.go(at, left).filter(|it| !it.fell)?.to;
        let left = self.strides.level(self.trip.to - end).length();
        (self.is_beside(end) && left < self.strides.side).then_some(end)
    }

    /// Whether the place is as high as something between its feet and its head, or one step away.
    fn is_beside(&self, at: Vec3) -> bool {
        let missing = self.trip.to - at;
        let height = (missing - self.strides.level(missing)).length();
        height <= self.strides.walker.half_height() + self.strides.walker.step()
    }

    /// The points until the place number `last`, without those that a straight line does not need.
    fn straight(&self, places: &[Place], last: usize) -> Vec<Vec3> {
        let mut way = Vec::new();
        let mut place = places.get(last);
        while let Some(found) = place {
            way.push(found);
            place = found.from.and_then(|from| places.get(from));
        }
        way.reverse();
        let mut points = Vec::new();
        let mut from = 0_usize;
        while let Some((start, rest)) = way.get(from..).and_then(<[_]>::split_first) {
            if rest.is_empty() {
                break;
            }
            let is_straight = |count: usize| {
                let between = rest.get(..count).unwrap_or_default();
                between.last().is_some_and(|end| {
                    !between.iter().any(|it| it.fell)
                        && self
                            .strides
                            .straight_to(start.at, end.at, MAX_TRIES * 2)
                            .is_some_and(|at| at.distance(end.at) < self.strides.side)
                })
            };
            // Twice as far each time, and then between the last two.
            let mut good = 1_usize;
            let mut bad = 2_usize;
            while bad <= rest.len() && is_straight(bad) {
                good = bad;
                bad = bad.saturating_mul(2);
            }
            bad = bad.min(rest.len().saturating_add(1));
            while bad.saturating_sub(good) > 1 {
                let middle = good.midpoint(bad);
                if is_straight(middle) { good = middle } else { bad = middle }
            }
            points.extend(rest.get(good.saturating_sub(1)).map(|place| place.at));
            from = from.saturating_add(good);
        }
        points
    }
}
