use std::ops::Range;

use glam::{Vec2, Vec4};

use crate::{Kind, MOST_CELLS, Moving, POINTS, Place, Point, Walls, mixed};

/// One side of the cells, across x or y. Those across x are at the left of their cell and those
/// across y under it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Side {
    pub(crate) speed: f32,
    /// Before the solver.
    pub(crate) before: f32,
    pub(crate) mass: f32,
    /// How full it is.
    pub(crate) full: f32,
    /// How far it moves to empty what is too full, in cells.
    pub(crate) moved: f32,
    /// How much the speed changes with a push: nothing for a wall.
    pub(crate) light: f32,
    /// The share that nothing covers, and the one that a body does.
    pub(crate) open: f32,
    pub(crate) covered: f32,
    /// The number of the body, from 1.
    pub(crate) body: u16,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Cell {
    /// Points that it has, and the sums of what they are.
    pub(crate) count: f32,
    pub(crate) density: f32,
    pub(crate) friction: f32,
    pub(crate) cohesion: f32,
    pub(crate) viscosity: f32,
    /// How full it is, seen from its middle, with the walls and bodies.
    pub(crate) full: f32,
}

pub(crate) struct Grid<'a> {
    pub(crate) place: &'a Place,
    pub(crate) stride: usize,
    /// The rows with matter, and two more on each side.
    pub(crate) live: Range<usize>,
    /// Those across x and those across y.
    pub(crate) sides: [Vec<Side>; 2],
    /// The speed of the sides while the solver works, close together in memory.
    pub(crate) speeds: [Vec<f32>; 2],
    pub(crate) cells: Vec<Cell>,
    /// How far each corner is from what is solid, in cells.
    pub(crate) far: Vec<f32>,
}

/// The share of the line between two corners that is out of something. A line along a wall is closed.
pub(crate) fn open_share(one: f32, other: f32) -> f32 {
    match (one > 0.0, other > 0.0) {
        (true, true) => 1.0,
        (false, false) => 0.0,
        (true, false) => one / (one - other),
        (false, true) => other / (other - one),
    }
}

/// Cells that a body is thinner here on each side. Matter gets under one that rests on the floor, and
/// lifts it.
const THIN: f32 = 0.5;

/// How full a cell is when its points are moved apart, and the most that it counts for.
const CROWDED: f32 = 1.5;
const MOST_APART: f32 = 3.0;

/// The way that a point goes to leave a crowd, in cells.
fn apart(mark: u16) -> Vec2 {
    let mixed = mixed(mark);
    let part = |bits: u16| f32::from(bits & 0xFF) / 255.0 - 0.5;
    Vec2::new(part(mixed), part(mixed >> 8)) * 0.2
}

impl<'a> Grid<'a> {
    pub(crate) fn new(
        place: &'a Place,
        walls: &Walls,
        bodies: &[Moving],
        points: &[Point],
    ) -> Self {
        let stride = place.stride();
        let count = place.cells();
        let mut far = walls.far.clone();
        let mut sides = [vec![Side::default(); count], vec![Side::default(); count]];
        let (low, high) = points.iter().fold((f32::MAX, 0.0_f32), |(low, high), it| {
            (low.min(it.place.y), high.max(it.place.y))
        });
        let row = |at: f32| (at / place.cell) as usize;
        let last = (row(high) + 4).min(place.size[1] + 1);
        let live = (row(low) + 1).saturating_sub(2).max(1) * stride + 1..last * stride - 1;
        for (sides, open) in sides.iter_mut().zip(&walls.open) {
            for (side, open) in sides[live.clone()].iter_mut().zip(&open[live.clone()]) {
                side.open = *open;
            }
        }
        let side = place.cell;
        for (number, body) in (1..).zip(bodies) {
            let reach = Vec2::splat(body.reach() + side * 2.0);
            let low = ((body.place - reach) / side).max(Vec2::ZERO);
            let high = ((body.place + reach) / side).max(Vec2::ZERO);
            let columns = low.x as usize..(high.x as usize).min(place.size[0]);
            for y in low.y as usize..(high.y as usize).min(place.size[1]) {
                for x in columns.clone() {
                    let index = place.index(x, y);
                    let at = Vec2::new(x as f32, y as f32) * side;
                    let corner =
                        |dx: f32, dy: f32| body.far(at + Vec2::new(dx, dy) * side) / side + THIN;
                    let here = corner(0.0, 0.0);
                    far[index] = far[index].min(here);
                    for (side, other) in sides.iter_mut().zip([corner(0.0, 1.0), corner(1.0, 0.0)])
                    {
                        let covered = 1.0 - open_share(here, other);
                        let side = &mut side[index];
                        let covered = covered.min(side.open);
                        if covered > 0.0 {
                            side.open -= covered;
                            if covered >= side.covered {
                                side.body = number;
                            }
                            side.covered += covered;
                        }
                    }
                }
            }
        }
        Self {
            place,
            stride,
            live,
            sides,
            speeds: Default::default(),
            cells: vec![Cell::default(); count],
            far,
        }
    }

    /// The share of a cell that is solid, about.
    fn solid(&self, index: usize) -> f32 {
        let s = self.stride;
        let get = |at: usize| self.far.get(at).copied().unwrap_or(1.0);
        let middle = (get(index) + get(index + 1) + get(index + s) + get(index + s + 1)) / 4.0;
        (0.5 - middle).clamp(0.0, 1.0)
    }

    /// Gives the mass and the speed of the points to the sides around them.
    pub(crate) fn gather(&mut self, points: &[Point], kinds: &[Kind]) {
        let (side, stride) = (self.place.cell, self.stride);
        let share = 1.0 / POINTS;
        // The mass, the push of it and how full they are.
        let mut sums = [vec![Vec4::ZERO; self.cells.len()], vec![Vec4::ZERO; self.cells.len()]];
        for point in points {
            let Some(kind) = kinds.get(usize::from(point.kind)) else { continue };
            let at = point.place / side;
            let own = &mut self.cells[(at.y as usize + 1) * stride + at.x as usize + 1];
            own.count += 1.0;
            own.density += kind.density;
            own.friction += kind.friction;
            own.cohesion += kind.cohesion;
            own.viscosity += kind.viscosity;
            let mass = kind.density * share;
            for (axis, sums) in sums.iter_mut().enumerate() {
                let shift = if axis == 0 { Vec2::new(0.0, 0.5) } else { Vec2::new(0.5, 0.0) };
                let (first, part) = around(at, shift, stride);
                let slope = Vec2::new(point.turn[0][axis], point.turn[1][axis]) * side;
                let one = |weight: f32, away: Vec2| {
                    let speed = point.speed[axis] + slope.dot(away);
                    Vec4::new(mass, mass * speed, share, 0.0) * weight
                };
                let [a, b, c, d] = corners(first, part, stride).map(|(_, w, away)| one(w, away));
                let low = &mut sums[first..first + 2];
                low[0] += a;
                low[1] += b;
                let high = &mut sums[first + stride..first + stride + 2];
                high[0] += c;
                high[1] += d;
            }
            let (first, part) = around(at, Vec2::splat(0.5), stride);
            for (index, weight, _) in corners(first, part, stride) {
                self.cells[index].full += weight * share;
            }
        }
        let live = self.live.clone();
        for (sides, sums) in self.sides.iter_mut().zip(&sums) {
            for (it, sum) in sides[live.clone()].iter_mut().zip(&sums[live.clone()]) {
                if sum.x > 0.0 {
                    (it.mass, it.speed, it.full) = (sum.x, sum.y / sum.x, sum.z);
                }
            }
        }
        // What is solid fills the cells beside it too.
        for index in live {
            if self.cells[index].count == 0.0 {
                continue;
            }
            let [low, middle, high] = [index - stride, index, index + stride].map(|row| {
                (self.solid(row - 1) + self.solid(row + 1)) * 0.125 + self.solid(row) * 0.75
            });
            self.cells[index].full += (low + high) * 0.125 + middle * 0.75;
        }
    }

    pub(crate) fn fall(&mut self, speed: Vec2) {
        for (axis, sides) in self.sides.iter_mut().enumerate() {
            for it in sides[self.live.clone()].iter_mut().filter(|it| it.mass > 0.0) {
                it.speed += speed[axis];
                it.before = it.speed;
            }
        }
    }

    /// Takes away the small speeds that the eddies of real matter would.
    pub(crate) fn calm(&mut self, seconds: f32, push: &[f32]) {
        /// The share of any speed that goes in a second, and that of a small one.
        const ALWAYS: f32 = 0.2;
        const SLOW: f32 = 2.0;
        for (axis, sides) in self.sides.iter_mut().enumerate() {
            let back = if axis == 0 { 1 } else { self.stride };
            for index in self.live.clone() {
                if push[index] > 0.0 && push[index - back] > 0.0 {
                    let it = &mut sides[index];
                    it.speed /=
                        1.0 + seconds * (ALWAYS + SLOW / (1.0 + it.speed * it.speed * 100.0));
                }
            }
        }
    }

    /// Gives the sides that are inside something the speed that slides along it.
    pub(crate) fn close(&mut self, bodies: &[Moving]) {
        let (stride, side) = (self.stride, self.place.cell);
        for axis in 0..2 {
            for index in self.live.clone() {
                let it = self.sides[axis][index];
                if it.mass == 0.0 || it.open > 0.0 {
                    continue;
                }
                let at = self.middle(axis, index);
                let solid = match bodies.get(usize::from(it.body).wrapping_sub(1)) {
                    Some(body) => body.speed_at(at),
                    None => Vec2::ZERO,
                };
                let other = 1 - axis;
                // The four sides of the other axis around this one.
                let near = if axis == 0 {
                    [index, index - 1, index + stride, index + stride - 1]
                } else {
                    [index, index + 1, index - stride, index - stride + 1]
                };
                let (sum, mass) = near.iter().fold((0.0, 0.0), |(sum, mass), near| {
                    let near = &self.sides[other][*near];
                    (sum + near.before * near.mass, mass + near.mass)
                });
                let mut speed = Vec2::ZERO;
                speed[axis] = it.before;
                speed[other] = if mass > 0.0 { sum / mass } else { 0.0 };
                let (_, normal) = self.far_at(at / side);
                let into = (speed - solid).dot(normal);
                self.sides[axis][index].speed = (speed - normal * into.min(0.0))[axis];
            }
        }
    }

    /// The middle of a side, in metres.
    pub(crate) fn middle(&self, axis: usize, index: usize) -> Vec2 {
        let shift = if axis == 0 { Vec2::new(0.0, 0.5) } else { Vec2::new(0.5, 0.0) };
        let corner =
            Vec2::new((index % self.stride) as f32 - 1.0, (index / self.stride) as f32 - 1.0);
        (corner + shift) * self.place.cell
    }

    /// Whether nothing solid is near a place in cells.
    fn is_far(&self, at: Vec2) -> bool {
        let first = (at.y as usize + 1) * self.stride + at.x as usize + 1;
        self.far.get(first).is_none_or(|far| *far >= 1.75)
    }

    /// How far a place in cells is from what is solid, and the way out of it.
    fn far_at(&self, at: Vec2) -> (f32, Vec2) {
        let (first, part) = around(at, Vec2::ZERO, self.stride);
        let get = |at: usize| self.far.get(at).copied().unwrap_or(1.0);
        let s = self.stride;
        let [a, b, c, d] = [first, first + 1, first + s, first + s + 1].map(get);
        let (low, high) = (a + (b - a) * part.x, c + (d - c) * part.x);
        let slope = Vec2::new((b - a) + (d - c - b + a) * part.y, high - low);
        (low + (high - low) * part.y, slope.normalize_or_zero())
    }

    /// Gives the points the speed of the sides around them, and moves them.
    pub(crate) fn scatter(&self, points: &mut [Point], seconds: f32, bodies: &[Moving]) {
        let side = self.place.cell;
        let stride = self.stride;
        let most = MOST_CELLS * side / seconds;
        // The speed of each side and how far it moves, close together in memory.
        let flows = self.sides.each_ref().map(|sides| {
            sides.iter().map(|it| Vec2::new(it.speed, it.moved)).collect::<Vec<Vec2>>()
        });
        for point in points {
            let at = point.place / side;
            let mut speed = Vec2::ZERO;
            let mut turn = [Vec2::ZERO; 2];
            let mut moved = Vec2::ZERO;
            for (axis, flows) in flows.iter().enumerate() {
                let shift = if axis == 0 { Vec2::new(0.0, 0.5) } else { Vec2::new(0.5, 0.0) };
                let (first, part) = around(at, shift, stride);
                let under = &flows[first..first + 2];
                let over = &flows[first + stride..first + stride + 2];
                let (a, b, c, d) = (under[0], under[1], over[0], over[1]);
                let (low, high) = (a + (b - a) * part.x, c + (d - c) * part.x);
                let here = low + (high - low) * part.y;
                (speed[axis], moved[axis]) = (here.x, here.y);
                turn[0][axis] = ((b - a) * (1.0 - part.y) + (d - c) * part.y).x / side;
                turn[1][axis] = (high - low).x / side;
            }
            point.speed = speed.clamp_length_max(most);
            point.turn = turn;
            let mut step = point.speed * seconds / side + moved;
            let full = self.cells[(at.y as usize + 1) * stride + at.x as usize + 1].full;
            if full > CROWDED {
                // Those at one place would go on together for ever.
                step += apart(point.mark) * (full - 1.0).min(MOST_APART);
            }
            let to = at.max(Vec2::ZERO);
            if !self.is_far(to) {
                // It stops just inside of what is solid, where the way out is known.
                step = step.clamp_length_max(self.far_at(to).0.max(0.0) + 1.0);
            }
            let mut to = (at + step) * side;
            /// Cells between a point and what is solid.
            const GAP: f32 = 0.1;
            if self.is_far((to / side).max(Vec2::ZERO)) {
                point.place = to;
                continue;
            }
            let (far, normal) = self.far_at((to / side).max(Vec2::ZERO));
            if far < GAP && normal != Vec2::ZERO {
                to += normal * ((GAP - far) * side);
                let body = bodies.iter().find(|it| it.far(to) < side * 0.5);
                let solid = body.map_or(Vec2::ZERO, |body| body.speed_at(to));
                let into = (point.speed - solid).dot(normal);
                point.speed -= normal * into.min(0.0);
            }
            point.place = to;
        }
    }
}

/// The first of the four places around `at` in the grid whose places are `shift` away from the corners
/// of the cells, and how far it is from it.
fn around(at: Vec2, shift: Vec2, stride: usize) -> (usize, Vec2) {
    // Cells go from 1, so nothing is negative.
    let from = at - shift + Vec2::ONE;
    let (x, y) = (from.x as usize, from.y as usize);
    (y * stride + x, from - Vec2::new(x as f32, y as f32))
}

/// Those four places, how much each one weighs, and how far each is.
fn corners(first: usize, part: Vec2, stride: usize) -> [(usize, f32, Vec2); 4] {
    let rest = Vec2::ONE - part;
    [
        (first, rest.x * rest.y, -part),
        (first + 1, part.x * rest.y, Vec2::new(rest.x, -part.y)),
        (first + stride, rest.x * part.y, Vec2::new(-part.x, rest.y)),
        (first + stride + 1, part.x * part.y, rest),
    ]
}
