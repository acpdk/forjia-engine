//! Smoke in the cells of a box. Each cell holds a fixed amount, and what is above it goes to those beside,
//! unless a wall is between them: it is round in the open, and in a building it takes the shape of the rooms.
//!
//! All of it is in `body.grid`, so it is saved with the game. The first number of a cell is how full it is,
//! which `smoke.wgsl` draws. The second one says what is on its six sides, one bit for each, and the third one is
//! what it still has to push to the others.

use forja_core::{Grid, Ray, Vec3, World};
use serde::Serialize;

/// Metres of a side of a cell. The sides of the box, and the walls, should be a whole number of them.
const CELL: f32 = 0.5;
/// Times that the cells push each other in a tick.
const PUSHES: usize = 4;
/// Of what two cells have too much, the share that goes to the other. From 1/6 on it never settles.
const PUSH: f32 = 0.125;
/// With no more than this in any cell, nothing pushes.
const SETTLED: f32 = 1.001;
/// Of the difference between two cells, the share that goes to the other in a tick without any push. It
/// softens the edge, and lets smoke out of a door that opens late.
const DRIFT: f32 = 0.0003;
/// A cell with less gives nothing to the others, so that the smoke has an end.
const LEAST: f32 = 0.05;
/// Ticks until the sides of a cell are looked at again, because doors open and walls break.
const LOOK_AGAIN: u64 = 60;
/// Of the life of a smoke, the share in which it fades.
const FADES: f32 = 0.25;
/// Cells towards x, y and z.
const WAYS: [[i32; 3]; 3] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
/// Of the second number of a cell: whether its sides were looked at.
const LOOKED: u32 = 64;
/// Exponent of e at which almost nothing is seen.
const NEARLY_HIDDEN: f32 = 3.0;

/// A smoke that starts with the game.
#[derive(Clone, Copy, Debug)]
pub struct Cloud {
    /// The entity whose box it may fill, with the material.
    pub room: &'static str,
    /// Cubic metres of it.
    pub volume: f32,
    /// Seconds that it takes to come out.
    pub fill: f32,
    /// Seconds until nothing is left.
    pub life: f32,
}

/// The cells of a smoke while they move.
struct Cells {
    size: [i32; 3],
    /// The lowest corner of the box.
    corner: Vec3,
    amounts: Vec<f32>,
    /// One bit for each open side: towards x, y and z, and then the opposite ones.
    sides: Vec<u32>,
}

impl Cloud {
    /// Moves it one tick, once the game has lasted so many `seconds`. It comes out of `from`.
    pub fn step<S: Serialize>(
        &self,
        world: &mut World<S>,
        from: Vec3,
        (seconds, tick): (f32, f32),
    ) {
        let Some(mut cells) = Cells::of(world, self.room) else { return };
        let given = |seconds: f32| {
            self.volume / (CELL * CELL * CELL) * (seconds / self.fill).clamp(0.0, 1.0)
        };
        let source = cells.number_of(cells.place_of(from));
        if let Some(amount) = source.and_then(|it| cells.amounts.get_mut(it)) {
            *amount += given(seconds) - given(seconds - tick);
        }
        cells.look(world);
        for _ in 0..PUSHES {
            if cells.amounts.iter().all(|it| *it <= SETTLED) {
                break;
            }
            cells.flow(|one, other| ((one - 1.0).max(0.0) - (other - 1.0).max(0.0)) * PUSH);
        }
        cells.flow(|one, other| (one.min(1.0) - other.min(1.0)) * DRIFT);
        let left = ((self.life - seconds) / (self.life * FADES)).clamp(0.0, 1.0);
        let Some(body) = world.bodies.get_mut(self.room) else { return };
        body.grid = cells.grid();
        if let Some(material) = &mut body.material {
            material.set("strength", left);
        }
    }
}

impl Cells {
    /// Those of the grid of `room`, or empty ones.
    fn of<S: Serialize>(world: &World<S>, room: &str) -> Option<Self> {
        let body = world.bodies.get(room)?;
        let size = (body.size / CELL).round().to_array().map(|it| it as u32);
        let grid = body.grid.clone().filter(|it| it.size() == size).or_else(|| Grid::new(size))?;
        let (amounts, sides) = grid.cells().iter().map(|it| (it[0] + it[2], it[1] as u32)).unzip();
        let size = size.map(|it| i32::try_from(it).unwrap_or_default());
        Some(Self { size, corner: body.position - body.size / 2.0, amounts, sides })
    }

    fn grid(&self) -> Option<Grid> {
        let mut grid = Grid::new(self.size.map(i32::unsigned_abs))?;
        for ((place, amount), sides) in self.places().zip(&self.amounts).zip(&self.sides) {
            grid.set(
                place.map(i32::unsigned_abs),
                [amount.min(1.0), *sides as f32, (amount - 1.0).max(0.0), 0.0],
            );
        }
        Some(grid)
    }

    /// The place of every cell, in order.
    fn places(&self) -> impl Iterator<Item = [i32; 3]> + use<> {
        let [width, height, depth] = self.size;
        (0..depth)
            .flat_map(move |z| (0..height).flat_map(move |y| (0..width).map(move |x| [x, y, z])))
    }

    fn place_of(&self, point: Vec3) -> [i32; 3] {
        ((point - self.corner) / CELL).floor().to_array().map(|it| it as i32)
    }

    fn middle_of(&self, place: [i32; 3]) -> Vec3 {
        self.corner + (Vec3::from_array(place.map(|it| it as f32)) + 0.5) * CELL
    }

    /// Where a cell is in the lists; nothing outside of the box.
    fn number_of(&self, place: [i32; 3]) -> Option<usize> {
        let is_inside = place.iter().zip(self.size).all(|(at, size)| (0..size).contains(at));
        let ([x, y, z], [width, height, _]) = (place, self.size);
        let row = z.checked_mul(height)?.checked_add(y)?;
        usize::try_from(row.checked_mul(width)?.checked_add(x)?).ok().filter(|_| is_inside)
    }

    /// Looks for walls around the cells that have something to give.
    fn look<S: Serialize>(&mut self, world: &World<S>) {
        let turn = world.tick() % LOOK_AGAIN;
        for ((number, place), at) in self.places().enumerate().zip(0_u64..) {
            let (amount, sides) = (self.amounts.get(number), self.sides.get(number));
            let is_known = sides.is_some_and(|it| it & LOOKED != 0) && at % LOOK_AGAIN != turn;
            if is_known || amount.is_none_or(|it| *it < LEAST) {
                continue;
            }
            let from = self.middle_of(place);
            let ways = WAYS.into_iter().chain(WAYS.map(|way| way.map(i32::wrapping_neg)));
            let open = (0..6_u32).zip(ways).filter(|(_, way)| {
                let direction = Vec3::from_array(way.map(|it| it as f32));
                world.cast_ray(&Ray { from, direction, length: CELL }, "").is_none()
            });
            let sides = open.fold(LOOKED, |all, (side, _)| all | 1 << side);
            if let Some(it) = self.sides.get_mut(number) {
                *it = sides;
            }
        }
    }

    /// Moves smoke between cells that touch, as `flow` says from the amounts of the two. All move at the
    /// same time, and nothing is lost.
    fn flow(&mut self, flow: impl Fn(f32, f32) -> f32) {
        let mut changes = vec![0.0; self.amounts.len()];
        let [width, height, _] = self.size.map(|it| usize::try_from(it).unwrap_or_default());
        // How far the next cell is in the lists.
        let ways = [1, width, width.saturating_mul(height)];
        let cells = self.amounts.iter().zip(&self.sides).enumerate();
        for ((number, (one, own)), place) in cells.zip(self.places()) {
            for (side, step) in ways.into_iter().enumerate() {
                let other = number.saturating_add(step);
                let next = self.amounts.get(other).zip(self.sides.get(other));
                let Some((next, its)) = next.filter(|(next, _)| *one > 0.0 || **next > 0.0) else {
                    continue;
                };
                // One of the two has looked, or neither has anything to give.
                let is_open = own & 1 << side != 0 || its & 8 << side != 0;
                let has_next = place.iter().zip(self.size).nth(side);
                if !is_open || has_next.is_none_or(|(at, size)| at.saturating_add(1) >= size) {
                    continue;
                }
                let gone = flow(*one, *next);
                for (index, change) in [(number, -gone), (other, gone)] {
                    if let Some(sum) = changes.get_mut(index) {
                        *sum += change;
                    }
                }
            }
        }
        for (amount, change) in self.amounts.iter_mut().zip(changes) {
            *amount += change;
        }
    }
}

/// The share of what is at `to` that is seen from `from` through the smoke of `room`, for the rules:
/// what nobody sees should not be shot at.
pub fn seen_through<S: Serialize>(world: &World<S>, room: &str, (from, to): (Vec3, Vec3)) -> f32 {
    let Some(cells) = Cells::of(world, room) else { return 1.0 };
    let material = world.bodies.get(room).and_then(|it| it.material.as_ref());
    let number = |name: &str| {
        material.and_then(|it| it.numbers.get(name)?.parts().first().copied()).unwrap_or(1.0)
    };
    let looks = (from.distance(to) / CELL * 2.0).ceil().max(1.0);
    let step = from.distance(to) / looks;
    let mut hidden = 0.0;
    for index in 0..looks as u32 {
        let place = cells.place_of(from.lerp(to, (index as f32 + 0.5) / looks));
        let amount = cells.number_of(place).and_then(|it| cells.amounts.get(it));
        // As `smoke.wgsl` does.
        let part =
            ((amount.copied().unwrap_or(0.0) * number("strength") - 0.2) / 0.6).clamp(0.0, 1.0);
        hidden += part * part * (3.0 - 2.0 * part) * step;
    }
    // Unlike that of `f32`, the same on every system.
    Vec3::splat(-hidden * NEARLY_HIDDEN / number("visibility")).exp().x
}
