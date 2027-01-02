use glam::Vec2;

use crate::Moving;
use crate::grid::{Grid, Side};

/// How much of what is too full is emptied in a tick.
const EMPTIES: f32 = 0.2;
/// Most cells that a point is moved to empty others.
const MOST: f32 = 0.2;
/// Times that the solver goes over the cells to empty them.
const EMPTYING: usize = 4;
/// How full a cell has to be to hold its neighbours.
const ROOMY: f32 = 0.9;
/// Metres per second that the flow of a cell may miss, and rounds to do at least.
const MISSES: f32 = 0.01;
const LEAST: usize = 4;
/// Pascals for each kilogram in a square metre that the inside of a liquid holds before it breaks. A
/// stream gets thin before it does.
const PULL: f32 = 0.6;
/// Goes a little past the answer of each cell, which finds that of all sooner.
const PAST: f32 = 1.5;

/// A cell with matter.
struct Full {
    index: usize,
    /// What is open of its left, right, lower and upper sides, and how much a push changes them.
    open: [f32; 4],
    lights: [f32; 4],
    /// The flow out of it that it wants at least, in metres per second.
    flow: f32,
    /// How much the flow changes with its push.
    light: f32,
    friction: f32,
    /// In pascals for this tick.
    cohesion: f32,
    /// The shear for each metre per second.
    thick: f32,
    /// The most that it pulls, in pascals for this tick, to stay together.
    pull: f32,
    has_body: bool,
    is_stiff: bool,
}

/// How a shear pushes the four sides that it touches.
type Arms = [(usize, usize, f32); 4];

impl Grid<'_> {
    /// Finds the speeds of the sides after a tick.
    pub(crate) fn solve(
        &mut self,
        seconds: f32,
        (push, shear): (&mut [f32], &mut [[f32; 2]]),
        bodies: &mut [Moving],
        rounds: usize,
    ) {
        let (side, stride) = (self.place.cell, self.stride);
        for sides in &mut self.sides {
            for it in &mut sides[self.live.clone()] {
                if it.open + it.covered <= 0.0 {
                    it.speed = 0.0;
                } else if it.mass > 0.0 {
                    // By how dense its matter is and not by how much there is: one beside a wall, with
                    // less, would fly.
                    it.light = it.full / (it.mass * side);
                }
            }
        }
        let mut full = Vec::new();
        for index in self.live.clone() {
            let cell = self.cells[index];
            if cell.count == 0.0 {
                push[index] = 0.0;
                shear[index] = [0.0; 2];
                continue;
            }
            let arms = arms_of_push(index, stride);
            let mut light = 0.0;
            let mut has_body = false;
            for (axis, at, _) in arms {
                let it = self.sides[axis][at];
                light += it.open * it.light;
                if it.body > 0 {
                    has_body = true;
                    light += it.covered * it.covered * side * self.lightness(axis, at, bodies);
                }
            }
            // One with room may be squeezed until it is full.
            let flow = (cell.full - ROOMY).clamp(-1.0, 0.0) * side / seconds;
            let (friction, cohesion, viscosity) = (
                cell.friction / cell.count,
                cell.cohesion / cell.count,
                cell.viscosity / cell.count,
            );
            let is_inside = [index - 1, index + 1, index - stride, index + stride]
                .iter()
                .all(|near| self.cells[*near].count > 0.0);
            let is_liquid = (friction == 0.0 || cohesion > 0.0) && is_inside && !has_body;
            let of = |what: fn(&Side) -> f32| arms.map(|(axis, at, _)| what(&self.sides[axis][at]));
            full.push(Full {
                index,
                open: of(|it| it.open),
                lights: of(|it| it.light),
                flow,
                light,
                friction: friction / (1.0 + friction * friction).sqrt(),
                cohesion: cohesion * seconds,
                thick: viscosity * seconds / side,
                pull: if is_liquid { PULL * cell.density / cell.count * seconds } else { 0.0 },
                has_body,
                is_stiff: friction > 0.0 || cohesion > 0.0 || viscosity > 0.05,
            });
        }
        full.retain(|it| it.light > 0.0);
        self.speeds = self.sides.each_ref().map(|it| it.iter().map(|it| it.speed).collect());
        // Starts from what held it before.
        for it in &full {
            for (axis, at, sign) in arms_of_push(it.index, stride) {
                self.press(axis, at, sign * push[it.index], bodies);
            }
            if it.is_stiff {
                for (part, value) in shear[it.index].into_iter().enumerate() {
                    for (axis, at, sign) in arms_of_shear(part, it.index, stride) {
                        self.pull(axis, at, sign * value, bodies);
                    }
                }
            } else {
                shear[it.index] = [0.0; 2];
            }
        }
        for round in 0..rounds {
            let mut worst = 0.0_f32;
            let mut go = |it: &Full| {
                worst = worst.max(self.squeeze(it, push, bodies));
                if it.is_stiff {
                    worst = worst.max(self.hold(it, push, shear, bodies));
                }
            };
            if round % 2 == 0 {
                full.iter().rev().for_each(&mut go);
            } else {
                full.iter().for_each(&mut go);
            }
            if worst < MISSES && round + 1 >= LEAST {
                break;
            }
        }
        for (sides, speeds) in self.sides.iter_mut().zip(&self.speeds) {
            for (side, speed) in sides.iter_mut().zip(speeds) {
                side.speed = *speed;
            }
        }
    }

    /// Finds how far the sides move to empty the cells that are too full, in cells. It is not a
    /// speed: what is pushed out does not fly away.
    pub(crate) fn empty(&mut self) {
        let stride = self.stride;
        let mut full = Vec::new();
        for index in self.live.clone() {
            let cell = self.cells[index];
            if cell.count == 0.0 {
                continue;
            }
            let arms = arms_of_push(index, stride);
            let open: f32 = arms.iter().map(|(axis, at, _)| self.sides[*axis][*at].open).sum();
            if open > 0.0 {
                full.push((index, (cell.full - 1.0) * EMPTIES, open, 0.0_f32));
            }
        }
        for round in 0..EMPTYING {
            let mut go = |it: &mut (usize, f32, f32, f32)| {
                let (index, wanted, open, push) = *it;
                let arms = arms_of_push(index, stride);
                let flow: f32 = arms
                    .iter()
                    .map(|(axis, at, sign)| {
                        let side = &self.sides[*axis][*at];
                        side.moved * side.open * sign
                    })
                    .sum();
                let new = (push + (wanted - flow) / open * PAST).max(0.0);
                it.3 = new;
                for (axis, at, sign) in arms {
                    let side = &mut self.sides[axis][at];
                    if side.open > 0.0 {
                        side.moved += (new - push) * sign;
                    }
                }
            };
            if round % 2 == 0 {
                full.iter_mut().rev().for_each(&mut go);
            } else {
                full.iter_mut().for_each(&mut go);
            }
        }
        for it in self.sides.iter_mut().flatten() {
            it.moved = it.moved.clamp(-MOST, MOST);
        }
    }

    /// Keeps a cell from being squeezed. Gives back how much its flow changed.
    fn squeeze(&mut self, it: &Full, push: &mut [f32], bodies: &mut [Moving]) -> f32 {
        let (index, stride) = (it.index, self.stride);
        let old = push[index];
        if !it.has_body {
            let [across, up] = &mut self.speeds;
            let across = &mut across[index..index + 2];
            let flow = across[1] * it.open[1] - across[0] * it.open[0]
                + up[index + stride] * it.open[3]
                - up[index] * it.open[2];
            let mut new = old + (it.flow - flow) / it.light * PAST;
            if new < 0.0 {
                // It keeps from growing, and does not suck.
                new = (old - flow / it.light * PAST).clamp(-it.pull, 0.0);
            }
            let change = new - old;
            push[index] = new;
            across[0] -= change * it.lights[0];
            across[1] += change * it.lights[1];
            up[index] -= change * it.lights[2];
            up[index + stride] += change * it.lights[3];
            return change.abs() * it.light;
        }
        let arms = arms_of_push(index, stride);
        let mut flow = 0.0;
        for (axis, at, sign) in arms {
            let side = self.sides[axis][at];
            flow += sign * self.speeds[axis][at] * side.open;
            if side.body > 0 {
                flow += sign * side.covered * self.speed_of_body(axis, at, bodies);
            }
        }
        let new = (old + (it.flow - flow) / it.light).max(0.0);
        push[index] = new;
        for (axis, at, sign) in arms {
            self.press(axis, at, sign * (new - old), bodies);
        }
        (new - old).abs() * it.light
    }

    /// Finds the shear that a cell and its lower left corner hold. Gives back how much it changed.
    fn hold(
        &mut self,
        it: &Full,
        push: &[f32],
        shear: &mut [[f32; 2]],
        bodies: &mut [Moving],
    ) -> f32 {
        let stride = self.stride;
        let mut worst = 0.0_f32;
        let index = it.index;
        for (part, old) in shear[index].into_iter().enumerate() {
            // The corner takes the push of the cells around it.
            let push = if part == 0 {
                push[index]
            } else {
                let near = [index, index - 1, index - stride, index - stride - 1];
                let (mut sum, mut count) = (0.0, 0.0);
                for near in near {
                    if self.cells[near].count > 0.0 {
                        sum += push[near];
                        count += 1.0;
                    }
                }
                sum / count
            };
            let arms = arms_of_shear(part, index, stride);
            let (mut rate, mut light) = (0.0, 0.0);
            let mut is_open = true;
            for (axis, at, sign) in arms {
                let side = self.sides[axis][at];
                if side.covered > 0.5 {
                    rate += sign * self.speed_of_body(axis, at, bodies);
                    light += self.place.cell * self.lightness(axis, at, bodies);
                } else {
                    // Nothing holds on to the air.
                    is_open &= side.mass > 0.0 || side.open <= 0.0;
                    rate += sign * self.speeds[axis][at];
                    light += side.light;
                }
            }
            let new = if is_open && light > 0.0 {
                let most = it.friction * push.max(0.0) + it.cohesion;
                let free = rate - light * old;
                let rigid = -free / light;
                if rigid.abs() <= most {
                    rigid
                } else {
                    -(free.signum() * most + it.thick * free) / (1.0 + it.thick * light)
                }
            } else {
                0.0
            };
            shear[index][part] = new;
            for (axis, at, sign) in arms {
                self.pull(axis, at, sign * (new - old), bodies);
            }
            worst = worst.max((new - old).abs() * light);
        }
        worst
    }

    /// Pushes a side, and the body that covers some of it.
    fn press(&mut self, axis: usize, at: usize, push: f32, bodies: &mut [Moving]) {
        let side = self.sides[axis][at];
        self.speeds[axis][at] += push * side.light;
        if side.body > 0 {
            self.push_body(axis, at, side, push * side.covered, bodies);
        }
    }

    /// Pulls along a side, or the body there.
    fn pull(&mut self, axis: usize, at: usize, pull: f32, bodies: &mut [Moving]) {
        let side = self.sides[axis][at];
        if side.covered > 0.5 {
            self.push_body(axis, at, side, pull, bodies);
        } else {
            self.speeds[axis][at] += pull * side.light;
        }
    }

    fn push_body(&self, axis: usize, at: usize, side: Side, push: f32, bodies: &mut [Moving]) {
        let away = self.middle(axis, at);
        let body = &mut bodies[usize::from(side.body) - 1];
        let away = away - body.place;
        let push = push * self.place.cell;
        body.speed[axis] += push * body.light;
        body.spin += push * body.loose * arm(axis, away);
    }

    fn speed_of_body(&self, axis: usize, at: usize, bodies: &[Moving]) -> f32 {
        let body = &bodies[usize::from(self.sides[axis][at].body) - 1];
        body.speed_at(self.middle(axis, at))[axis]
    }

    fn lightness(&self, axis: usize, at: usize, bodies: &[Moving]) -> f32 {
        let body = &bodies[usize::from(self.sides[axis][at].body) - 1];
        let arm = arm(axis, self.middle(axis, at) - body.place);
        body.light + arm * arm * body.loose
    }
}

fn arm(axis: usize, away: Vec2) -> f32 {
    if axis == 0 { -away.y } else { away.x }
}

/// A push goes out of its cell.
fn arms_of_push(index: usize, stride: usize) -> Arms {
    [(0, index, -1.0), (0, index + 1, 1.0), (1, index, -1.0), (1, index + stride, 1.0)]
}

/// The first shear makes a cell wider and lower, and the second one leans its lower left corner.
fn arms_of_shear(part: usize, index: usize, stride: usize) -> Arms {
    if part == 0 {
        [(0, index, -1.0), (0, index + 1, 1.0), (1, index, 1.0), (1, index + stride, -1.0)]
    } else {
        [(0, index, 1.0), (0, index - stride, -1.0), (1, index, 1.0), (1, index - 1, -1.0)]
    }
}
