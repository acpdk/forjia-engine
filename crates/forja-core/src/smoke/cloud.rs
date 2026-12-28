//! The smoke of one entity, in cells that push each other.

use std::collections::BTreeMap;

use forja_schema::Smoke;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Metres of a side of a cell.
const CELL: f32 = 0.5;
/// Steps in a second of game time, whatever its ticks are.
const STEPS_PER_SECOND: f32 = 120.0;
/// Most steps in one tick. A smoke that starts in the past takes some ticks to be as it should.
const MAX_STEPS: u64 = 120;
/// Times that the cells push each other in a step.
const PUSHES: usize = 4;
/// Of what two cells have too much, the share of the difference that goes from one to the other.
/// From 1/6 on it would never settle.
const PUSH: f32 = 0.125;
/// Of the difference between two cells, the share that goes from one to the other in a step without
/// any push. It softens the edge, and lets smoke out of a door that opens late.
const DRIFT: f32 = 0.0003;
/// A cell with less does not reach new ones, so that a smoke has an end.
const LEAST: f32 = 0.05;
/// Excess that no longer moves anything.
const SETTLED: f32 = 0.001;
/// Each cell looks at its sides again after so many steps, because doors open and walls break.
const LOOK_AGAIN: u64 = 60;
/// Cells that a smoke goes away from where it started, along each axis: 16 metres.
const REACH: i32 = 32;
/// Of the life of a smoke, the share in which it fades.
const FADES: f32 = 0.25;

/// Says how much of the way between two places, from 0 to 1, is free before something stops smoke.
/// Nothing when all of it is.
pub(super) type Walls<'a> = dyn Fn(Vec3, Vec3) -> Option<f32> + 'a;

/// A cell, counted from the centre of the level.
type Place = [i32; 3];

/// The smoke that came out of an entity.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(try_from = "Saved")]
pub(super) struct Cloud {
    /// The one of its [`Smoke`], to notice that it starts again.
    pub(super) start: u64,
    /// Seconds since its start.
    age: f32,
    steps: u64,
    origin: Option<Place>,
    cells: Vec<Cell>,
    /// Where each cell is in `cells`.
    #[serde(skip)]
    index: BTreeMap<Place, usize>,
}

/// A [`Cloud`] in a saved game.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    start: u64,
    age: f32,
    steps: u64,
    origin: Option<Place>,
    cells: Vec<Cell>,
}

impl TryFrom<Saved> for Cloud {
    type Error = String;

    /// Cells too far away would need a table without end to be drawn.
    fn try_from(Saved { start, age, steps, origin, cells }: Saved) -> Result<Self, String> {
        let mut index = BTreeMap::new();
        for (number, Cell { place, .. }) in cells.iter().enumerate() {
            let is_far = !origin.is_some_and(|origin| is_near(*place, origin));
            if is_far || index.insert(*place, number).is_some() {
                return Err(format!("a cell of smoke at {place:?} is too far away or repeated"));
            }
        }
        Ok(Self { start, age, steps, origin, cells, index })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cell {
    place: Place,
    /// 1 when it is full. More pushes the smoke to its neighbours.
    amount: f32,
    sides: [Side; 6],
}

/// What is on a side of a cell: towards x, y and z, and then the opposite ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
enum Side {
    /// Nobody has looked.
    #[default]
    Unknown,
    /// Nothing stops the smoke, but no cell is there yet.
    Free,
    /// The cell with this number.
    Open(usize),
    /// Something, at this share of the way to the middle of the next cell.
    Wall(f32),
}

/// How much smoke there is around a cloud, in a grid finer than its cells.
pub(super) struct Grid {
    /// The lowest corner, in metres.
    pub(super) corner: Vec3,
    /// How many places along x, y and z.
    pub(super) size: [usize; 3],
    /// From 0 to 255, first along x, then y and then z.
    pub(super) amounts: Vec<u8>,
}

/// Places of a [`Grid`] along a side of a cell.
const FINER: usize = 2;
/// Share of the way to the next cell where the places of a [`Grid`] are.
const NEAR: f32 = 0.25;
/// Metres between two places of a [`Grid`].
pub(super) const GRID_METRES: f32 = CELL / FINER as f32;

impl Cloud {
    /// Before its first step. `age` is above 0 when it should have started before.
    pub(super) fn new(start: u64, age: f32) -> Self {
        Self { start, age, steps: 0, origin: None, cells: Vec::new(), index: BTreeMap::new() }
    }

    /// Lets `seconds` pass. The smoke comes out of `from`.
    pub(super) fn advance(&mut self, seconds: f32, smoke: &Smoke, from: Vec3, walls: &Walls) {
        self.age += seconds;
        // The small part is for the ticks that do not last an exact number.
        let due = (self.age * STEPS_PER_SECOND + 0.01) as u64;
        for _ in 0..due.saturating_sub(self.steps).min(MAX_STEPS) {
            self.step(smoke, from, walls);
        }
    }

    /// Whether nothing is left of it.
    pub(super) fn has_ended(&self, smoke: &Smoke) -> bool {
        self.age >= smoke.life
    }

    /// From 1 to 0 while it fades.
    pub(super) fn strength(&self, smoke: &Smoke) -> f32 {
        ((smoke.life - self.age) / (smoke.life * FADES)).clamp(0.0, 1.0)
    }

    fn step(&mut self, smoke: &Smoke, from: Vec3, walls: &Walls) {
        let before = self.given(smoke);
        self.steps = self.steps.saturating_add(1);
        let more = self.given(smoke) - before;
        if more > 0.0
            && let Some(source) = self.source(from, walls)
            && let Some(cell) = self.cells.get_mut(source)
        {
            cell.amount += more;
        }
        self.look_again(walls);
        self.reach_out(walls);
        for _ in 0..PUSHES {
            if self.cells.iter().all(|cell| cell.amount <= 1.0 + SETTLED) {
                break;
            }
            self.flow(|one, other| ((one - 1.0).max(0.0) - (other - 1.0).max(0.0)) * PUSH);
        }
        self.flow(|one, other| (one.min(1.0) - other.min(1.0)) * DRIFT);
    }

    /// Cells that came out until now.
    fn given(&self, smoke: &Smoke) -> f32 {
        let part = (self.steps as f32 / (smoke.fill * STEPS_PER_SECOND)).min(1.0);
        smoke.volume / (CELL * CELL * CELL) * part
    }

    /// The cell where the smoke comes out: the nearest without a wall in between, because the middle
    /// of the one of `from` may be behind one.
    fn source(&mut self, from: Vec3, walls: &Walls) -> Option<usize> {
        let place = place_of(from);
        let around =
            (-1..=1).flat_map(|x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| [x, y, z])));
        let mut around: Vec<Place> = around.map(|by| moved(place, by)).collect();
        let away = |place: &Place| middle_of(*place).distance_squared(from);
        around.sort_by(|a, b| away(a).total_cmp(&away(b)));
        let place = around.into_iter().find(|it| walls(from, middle_of(*it)).is_none())?;
        let origin = *self.origin.get_or_insert(place);
        is_near(place, origin).then(|| self.cell_at(place))
    }

    /// The number of the cell of a place, which is made if there is none.
    fn cell_at(&mut self, place: Place) -> usize {
        *self.index.entry(place).or_insert_with(|| {
            self.cells.push(Cell { place, amount: 0.0, sides: Default::default() });
            self.cells.len().saturating_sub(1)
        })
    }

    /// Looks at the sides of some cells again.
    fn look_again(&mut self, walls: &Walls) {
        let turn = (self.steps % LOOK_AGAIN) as usize;
        for number in (turn..self.cells.len()).step_by(LOOK_AGAIN as usize) {
            for side in 0..6 {
                let Some(cell) = self.cells.get(number) else { continue };
                // The other cell looks at an open side of the last three.
                match cell.sides.get(side) {
                    Some(Side::Open(_)) if side >= 3 => {}
                    None | Some(Side::Unknown) => {}
                    Some(_) => self.look(number, side, walls),
                }
            }
        }
    }

    /// Writes what is on a side of a cell, in the next one too.
    fn look(&mut self, number: usize, side: usize, walls: &Walls) {
        let Some(place) = self.cells.get(number).map(|cell| cell.place) else { return };
        let next = beside(place, side);
        let is_near = self.origin.is_some_and(|origin| is_near(next, origin));
        let wall = if is_near { walls(middle_of(place), middle_of(next)) } else { Some(1.0) };
        let other = self.index.get(&next).copied();
        let found = wall.map(Side::Wall).or(other.map(Side::Open)).unwrap_or(Side::Free);
        self.set_side(number, side, found);
        if let Some(other) = other {
            let back = wall.map_or(Side::Open(number), |part| Side::Wall(1.0 - part));
            self.set_side(other, opposite(side), back);
        }
    }

    fn set_side(&mut self, number: usize, side: usize, found: Side) {
        if let Some(it) = self.cells.get_mut(number).and_then(|cell| cell.sides.get_mut(side)) {
            *it = found;
        }
    }

    /// Joins the cells that have something to give with those around, which are made if needed.
    fn reach_out(&mut self, walls: &Walls) {
        for number in 0..self.cells.len() {
            for side in 0..6 {
                let Some(cell) = self.cells.get(number) else { continue };
                if cell.amount < LEAST {
                    break;
                }
                let place = cell.place;
                let seen = cell.sides.get(side).copied();
                if seen == Some(Side::Unknown) {
                    self.look(number, side, walls);
                }
                let seen = self.cells.get(number).and_then(|cell| cell.sides.get(side)).copied();
                if seen == Some(Side::Free) {
                    let other = self.cell_at(beside(place, side));
                    self.set_side(number, side, Side::Open(other));
                    self.set_side(other, opposite(side), Side::Open(number));
                }
            }
        }
    }

    /// Moves smoke between cells that touch, as `flow` says from the amounts of the two. All move at
    /// the same time, and nothing is lost.
    fn flow(&mut self, flow: impl Fn(f32, f32) -> f32) {
        let mut changes = vec![0.0; self.cells.len()];
        for (number, cell) in self.cells.iter().enumerate() {
            for side in cell.sides.iter().take(3) {
                let Side::Open(other) = *side else { continue };
                let Some(next) = self.cells.get(other) else { continue };
                let gone = flow(cell.amount, next.amount);
                for (index, change) in [(number, -gone), (other, gone)] {
                    if let Some(sum) = changes.get_mut(index) {
                        *sum += change;
                    }
                }
            }
        }
        for (cell, change) in self.cells.iter_mut().zip(changes) {
            cell.amount += change;
        }
    }

    /// The lowest and the highest corner of what it fills, with a cell around.
    pub(super) fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let (low, high) = self.ends()?;
        Some((middle_of(low) - CELL / 2.0, middle_of(high) + CELL / 2.0))
    }

    /// The first and the last cells, with one around.
    fn ends(&self) -> Option<(Place, Place)> {
        let first = self.cells.first()?.place;
        let mut ends = (first, first);
        for cell in &self.cells {
            for ((low, high), at) in ends.0.iter_mut().zip(&mut ends.1).zip(cell.place) {
                (*low, *high) = ((*low).min(at), (*high).max(at));
            }
        }
        Some((moved(ends.0, [-1; 3]), moved(ends.1, [1; 3])))
    }

    /// How full a point is, from 0 to 1, without looking through walls.
    pub(super) fn amount_at(&self, point: Vec3) -> f32 {
        amount_at(&|place| self.cells.get(*self.index.get(&place)?), point)
    }

    /// Everything that is seen of it.
    pub(super) fn grid(&self) -> Option<Grid> {
        let (low, high) = self.ends()?;
        let mut size = [0; 3];
        for ((size, low), high) in size.iter_mut().zip(low).zip(high) {
            *size = usize::try_from(high.saturating_sub(low)).ok()?.saturating_add(1);
        }
        let number_of = |place| number_in(size, low, place);
        let count = size.iter().product();
        let mut amounts = vec![0.0; count];
        // How much of the next cell there is in each half of a cell, for each side.
        let mut shares = vec![[NEAR; 6]; count];
        for cell in &self.cells {
            if let Some(it) = number_of(cell.place).and_then(|at| amounts.get_mut(at)) {
                *it = cell.amount.min(1.0);
            }
            for (side, seen) in cell.sides.iter().enumerate() {
                let Side::Wall(part) = *seen else { continue };
                let next = beside(cell.place, side);
                for (place, side, part) in
                    [(cell.place, side, part), (next, opposite(side), 1.0 - part)]
                {
                    let shares = number_of(place).and_then(|at| shares.get_mut(at));
                    if let Some(it) = shares.and_then(|it| it.get_mut(side)) {
                        *it = if NEAR > part { 1.0 } else { 0.0 };
                    }
                }
            }
        }
        // The same as `mixed`, one axis after another, which is much faster for so many places.
        let [width, height, _] = size;
        let halves = halved(&amounts, 1, &shares, (2, width.saturating_mul(height)));
        let halves = halved(&halves, 2, &shares, (1, width));
        let halves = halved(&halves, 4, &shares, (0, 1));
        let finer = size.map(|cells| cells.saturating_mul(FINER));
        let [across, up, deep] = finer;
        let mut amounts = Vec::with_capacity(finer.iter().product());
        for z in 0..deep {
            for y in 0..up {
                let row = (z / FINER).saturating_mul(height).saturating_add(y / FINER);
                let half =
                    (z % FINER).saturating_mul(4).saturating_add((y % FINER).saturating_mul(2));
                for x in 0..across {
                    let cell = row.saturating_mul(width).saturating_add(x / FINER);
                    let at = cell.saturating_mul(8).saturating_add(half).saturating_add(x % FINER);
                    let amount = halves.get(at).copied().unwrap_or_default();
                    amounts.push((amount * 255.0 + 0.5) as u8);
                }
            }
        }
        Some(Grid { corner: middle_of(low) - CELL / 2.0, size: finer, amounts })
    }

    #[cfg(test)]
    pub(super) fn cells(&self) -> impl Iterator<Item = (Vec3, f32)> {
        self.cells.iter().map(|cell| (middle_of(cell.place), cell.amount))
    }
}

/// The smoke at a point: that of its cell mixed with those of the nearest ones, but only up to the
/// walls between them. `find` gives the cell of a place.
fn amount_at<'a>(find: &impl Fn(Place) -> Option<&'a Cell>, point: Vec3) -> f32 {
    let place = place_of(point);
    let away = (point - middle_of(place)) / CELL;
    let ways = [(away.x, 0, 3), (away.y, 1, 4), (away.z, 2, 5)];
    mixed(find, place, &ways.map(|(by, up, down)| (if by < 0.0 { down } else { up }, by.abs())))
}

/// Mixes a cell with the ones beside it on some sides, each by how near the point is to it.
fn mixed<'a>(
    find: &impl Fn(Place) -> Option<&'a Cell>,
    place: Place,
    ways: &[(usize, f32)],
) -> f32 {
    let Some((&(side, near), rest)) = ways.split_first() else {
        return find(place).map_or(0.0, |cell| cell.amount.min(1.0));
    };
    let next = beside(place, side);
    match wall_between(find, place, side) {
        Some(part) if near > part => mixed(find, next, rest),
        Some(_) => mixed(find, place, rest),
        None => mixed(find, place, rest) * (1.0 - near) + mixed(find, next, rest) * near,
    }
}

/// Cuts each cell, or part of it, in two halves along `axis`, mixed with the next cell as `shares`
/// says. Each cell has `parts` values, and the next one is `step` cells further. Nothing goes from
/// one end of the table to the other, because the cells there are empty.
fn halved(
    values: &[f32],
    parts: usize,
    shares: &[[f32; 6]],
    (axis, step): (usize, usize),
) -> Vec<f32> {
    let step = step.saturating_mul(parts);
    let mut halves = Vec::with_capacity(values.len().saturating_mul(2));
    for (number, (cell, shares)) in values.chunks_exact(parts).zip(shares).enumerate() {
        let start = number.saturating_mul(parts);
        let share_of = |side: usize| shares.get(side).copied().unwrap_or_default();
        let (down, up) = (share_of(opposite(axis)), share_of(axis));
        for (at, own) in (start..).zip(cell) {
            let before = at.checked_sub(step).and_then(|it| values.get(it)).copied();
            let after = values.get(at.saturating_add(step)).copied();
            for (next, share) in [(before, down), (after, up)] {
                halves.push(own * (1.0 - share) + next.unwrap_or_default() * share);
            }
        }
    }
    halves
}

/// Where the wall between a cell and the next one is, if one of them knows of it.
fn wall_between<'a>(
    find: &impl Fn(Place) -> Option<&'a Cell>,
    place: Place,
    side: usize,
) -> Option<f32> {
    let seen = |place, side: usize| find(place)?.sides.get(side).copied();
    match seen(place, side) {
        Some(Side::Wall(part)) => Some(part),
        Some(Side::Free | Side::Open(_)) => None,
        None | Some(Side::Unknown) => match seen(beside(place, side), opposite(side)) {
            Some(Side::Wall(part)) => Some(1.0 - part),
            _ => None,
        },
    }
}

/// Where a cell is in a table that starts at `low`.
fn number_in(size: [usize; 3], low: Place, place: Place) -> Option<usize> {
    let mut number = 0_usize;
    for ((size, low), at) in size.into_iter().zip(low).zip(place).rev() {
        let at = usize::try_from(at.checked_sub(low)?).ok().filter(|at| *at < size)?;
        number = number.saturating_mul(size).saturating_add(at);
    }
    Some(number)
}

fn place_of(point: Vec3) -> Place {
    (point / CELL).floor().to_array().map(|it| it as i32)
}

fn middle_of(place: Place) -> Vec3 {
    (Vec3::from_array(place.map(|it| it as f32)) + 0.5) * CELL
}

fn moved(place: Place, by: Place) -> Place {
    let [x, y, z] = place;
    let [right, up, front] = by;
    [x.saturating_add(right), y.saturating_add(up), z.saturating_add(front)]
}

fn beside(place: Place, side: usize) -> Place {
    const WAYS: [Place; 6] = [[1, 0, 0], [0, 1, 0], [0, 0, 1], [-1, 0, 0], [0, -1, 0], [0, 0, -1]];
    moved(place, WAYS.get(side).copied().unwrap_or_default())
}

fn opposite(side: usize) -> usize {
    side.wrapping_add(3) % 6
}

fn is_near(place: Place, origin: Place) -> bool {
    place.into_iter().zip(origin).all(|(at, from)| at.abs_diff(from) <= REACH.unsigned_abs())
}
