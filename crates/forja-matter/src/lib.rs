//! Liquids and grains in 2D: water, mud, lava or sand are the same thing with other numbers.
//!
//! Points carry the matter, and a grid decides how it moves (APIC). In each cell one solver finds the
//! push that keeps the matter from being squeezed, and the shear that its friction, cohesion and
//! viscosity can hold, together with the speed of the bodies that it touches. That is why heaps
//! stay, wood floats and stone sinks without a rule for any of them.
//!
//! It only adds, multiplies, divides and takes square roots, in one order, so it gives the same bits
//! on every system.

#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "every index is of a padded grid"
)]

mod bodies;
mod grid;
mod solve;

pub use bodies::{Form, Moving};
use glam::Vec2;
use serde::{Deserialize, Serialize};

use grid::Grid;

/// Points of matter in a full cell.
pub const POINTS: f32 = 4.0;
/// Times that the solver goes over the cells in each tick.
const ROUNDS: usize = 16;
/// Ticks between two sorts of the points.
const SORTS: u32 = 32;
/// Steps without moving after which matter rests.
const RESTS: u32 = 30;
/// Metres per second that all of it together may have to be still, and the fastest point. Less than
/// what falls has after two steps.
const STILL: f32 = 0.01;
const FASTEST: f32 = 0.32;
/// Cells that something crosses at most in a tick.
const MOST_CELLS: f32 = 2.5;

/// How a substance moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kind {
    /// Kilograms in each square metre.
    pub density: f32,
    /// How steep it piles up: the tangent of the angle of a heap. 0 flows flat.
    pub friction: f32,
    /// The pull, in pascals, that it holds without breaking.
    pub cohesion: f32,
    /// How thick it is, in pascals for a second. Water has 0.001 and honey 10.
    pub viscosity: f32,
}

/// What a point turns into when it is beside another substance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turning {
    /// Its substance.
    pub from: u8,
    /// The one beside it.
    pub near: u8,
    /// Its new one.
    pub into: u8,
}

/// One point of matter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Point {
    /// Metres from the lower left corner.
    pub place: Vec2,
    /// Metres per second.
    pub speed: Vec2,
    /// How the speed changes to the right and up.
    pub turn: [Vec2; 2],
    /// Its substance.
    pub kind: u8,
    /// Tells it from the others, for how it looks.
    pub mark: u16,
}

/// All the matter of a box.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Matter {
    /// Every point.
    pub points: Vec<Point>,
    next: u16,
    /// Ticks since it began.
    age: u32,
    /// Steps since something moved.
    still: u32,
    /// What held each cell in the last tick, so that the next one starts near its answer.
    push: Vec<f32>,
    shear: Vec<[f32; 2]>,
}

/// The box where matter moves: how many cells and how large they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Cells to the right and up.
    pub size: [usize; 2],
    /// Metres of the side of a cell.
    pub cell: f32,
}

/// How far each corner of the grid is from what never moves, in cells. Negative inside.
#[derive(Clone, Debug, PartialEq)]
pub struct Walls {
    pub(crate) far: Vec<f32>,
    /// What is open of the lines up and to the right of each corner.
    pub(crate) open: [Vec<f32>; 2],
}

/// Other bits for each mark, which go in steps.
fn mixed(mark: u16) -> u16 {
    (mark ^ (mark >> 7)).wrapping_mul(0x9E3B)
}

impl Place {
    fn stride(&self) -> usize {
        self.size[0] + 2
    }
    fn cells(&self) -> usize {
        self.stride() * (self.size[1] + 2)
    }
    fn index(&self, x: usize, y: usize) -> usize {
        (y + 1) * self.stride() + x + 1
    }
}

impl Walls {
    /// How far each corner is, in cells, row by row from the bottom.
    pub fn far(&self) -> &[f32] {
        &self.far
    }

    /// `far` says how far a place is, in metres from the lower left corner, from the nearest wall.
    pub fn new(place: &Place, mut far: impl FnMut(Vec2) -> f32) -> Self {
        let mut all = vec![1.0; place.cells()];
        for (index, it) in all.iter_mut().enumerate() {
            let (x, y) = (index % place.stride(), index / place.stride());
            let at = Vec2::new(x as f32 - 1.0, y as f32 - 1.0) * place.cell;
            *it = (far(at) / place.cell).clamp(-2.0, 2.0);
        }
        let open = |step: usize| {
            let share = |(index, here): (usize, &f32)| {
                grid::open_share(*here, all.get(index + step).copied().unwrap_or(1.0))
            };
            all.iter().enumerate().map(share).collect()
        };
        let open = [open(place.stride()), open(1)];
        Self { far: all, open }
    }
}

impl Matter {
    /// Whether it never moved.
    pub fn is_new(&self) -> bool {
        self.push.is_empty()
    }

    /// Takes away the points that are inside of the walls.
    pub fn leave(&mut self, place: &Place, walls: &Walls) {
        let stride = place.stride();
        self.points.retain(|it| {
            let at = it.place / place.cell;
            let first = (at.y as usize + 1) * stride + at.x as usize + 1;
            let far = |index: usize| walls.far.get(index).copied().unwrap_or(1.0);
            let part = at.fract();
            let low = far(first) + (far(first + 1) - far(first)) * part.x;
            let high =
                far(first + stride) + (far(first + stride + 1) - far(first + stride)) * part.x;
            low + (high - low) * part.y > 0.0
        });
    }

    /// Fills the free room of some places, all between two corners. Gives back how many square metres
    /// it took.
    pub fn add(
        &mut self,
        place: &Place,
        (low, high): (Vec2, Vec2),
        is_in: impl Fn(Vec2) -> bool,
        (kind, speed): (u8, Vec2),
    ) -> f32 {
        // As many small cells as points a cell has.
        let side = place.cell / POINTS.sqrt();
        let most = [place.size[0] * 2, place.size[1] * 2];
        let small = |at: Vec2| {
            let at = (at / side).max(Vec2::ZERO);
            [(at.x as usize).min(most[0]), (at.y as usize).min(most[1])]
        };
        let ([left, bottom], [right, top]) = (small(low), small(high + side));
        let width = right - left;
        let mut taken = vec![false; width * (top - bottom)];
        for point in &self.points {
            let [x, y] = small(point.place);
            if (left..right).contains(&x) && (bottom..top).contains(&y) {
                taken[(y - bottom) * width + x - left] = true;
            }
        }
        self.wake();
        let mut count = 0.0;
        for (index, _) in taken.iter().enumerate().filter(|(_, it)| !**it) {
            let at = Vec2::new((index % width + left) as f32, (index / width + bottom) as f32);
            // Out of line, or a stream would be a pile of rows.
            let mixed = mixed(self.next);
            let part = |bits: u16| f32::from(bits & 0xFF) / 255.0 - 0.5;
            let away = Vec2::new(part(mixed), part(mixed >> 8)) * 0.7;
            let at = (at + 0.5 + away) * side;
            if is_in(at) {
                self.points.push(Point {
                    place: at,
                    speed,
                    kind,
                    mark: self.next,
                    ..Point::default()
                });
                // Goes over every number before it repeats one, and jumps far.
                self.next = self.next.wrapping_add(40_503);
                count += 1.0;
            }
        }
        count * side * side
    }

    /// Changes the points that are beside what changes them.
    fn turn(&mut self, place: &Place, turnings: &[Turning]) {
        if turnings.is_empty() {
            return;
        }
        let index =
            |at: Vec2| place.index((at.x / place.cell) as usize, (at.y / place.cell) as usize);
        let mut has = vec![0_u32; place.cells()];
        for point in &self.points {
            has[index(point.place)] |= 1 << (point.kind % 32);
        }
        for point in &mut self.points {
            let here = has[index(point.place)];
            let turning = turnings
                .iter()
                .find(|it| it.from == point.kind && here & (1 << (it.near % 32)) != 0);
            if let Some(turning) = turning {
                point.kind = turning.into;
            }
        }
    }

    /// Puts the points in the order of their cells now and then, so that those that are near each
    /// other are so in memory too.
    fn sort(&mut self, place: &Place) {
        self.age = self.age.wrapping_add(1);
        if self.age % SORTS != 1 {
            return;
        }
        let cell = |it: &Point| {
            place.index((it.place.x / place.cell) as usize, (it.place.y / place.cell) as usize)
        };
        self.points.sort_by_key(cell);
    }

    /// Whether nothing would move: all has been still for a while, and what touches it does not move
    /// and is not held by it.
    fn rests(&self, place: &Place, bodies: &[Moving]) -> bool {
        self.still >= RESTS
            && !bodies.iter().any(|it| {
                let is_fixed = it.light == 0.0 && it.speed == Vec2::ZERO && it.spin == 0.0;
                !is_fixed && self.points.iter().any(|point| it.far(point.place) < place.cell * 2.0)
            })
    }

    /// Lets what rests move again, after a change around it.
    pub fn wake(&mut self) {
        self.still = 0;
    }

    /// Takes away what is out of the box, where the grid has no cells.
    fn keep_inside(&mut self, place: &Place) {
        let most = Vec2::new(place.size[0] as f32, place.size[1] as f32) * place.cell;
        self.points.retain(|it| it.place.cmpgt(Vec2::ZERO).all() && it.place.cmplt(most).all());
    }

    /// Moves everything during `seconds`. The bodies get the pushes of the matter in their speeds,
    /// where `gravity` is not yet counted.
    pub fn step(
        &mut self,
        (place, walls, kinds, turnings): (&Place, &Walls, &[Kind], &[Turning]),
        (seconds, gravity): (f32, Vec2),
        bodies: &mut [Moving],
    ) {
        self.keep_inside(place);
        if self.points.is_empty() || self.rests(place, bodies) {
            return;
        }
        self.push.resize(place.cells(), 0.0);
        self.shear.resize(place.cells(), [0.0; 2]);
        self.sort(place);
        let mut grid = Grid::new(place, walls, bodies, &self.points);
        grid.gather(&self.points, kinds);
        grid.fall(gravity * seconds);
        bodies.iter_mut().for_each(|it| it.add_others(gravity * seconds, 1.0));
        grid.solve(seconds, (&mut self.push, &mut self.shear), bodies, ROUNDS);
        grid.calm(seconds, &self.push);
        grid.close(bodies);
        grid.empty();
        grid.scatter(&mut self.points, seconds, bodies);
        bodies.iter_mut().for_each(|it| it.add_others(gravity * seconds, -1.0));

        self.keep_inside(place);
        let (sum, most) = self.points.iter().fold((0.0, 0.0_f32), |(sum, most), it| {
            let speed = it.speed.length();
            (sum + speed, most.max(speed))
        });
        let is_still = most < FASTEST && sum < STILL * self.points.len() as f32;
        self.still = if is_still { self.still.saturating_add(1) } else { 0 };
        self.turn(place, turnings);
    }
}
