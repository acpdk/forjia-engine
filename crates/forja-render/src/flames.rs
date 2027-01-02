//! The pictures of flames. The engine computes the air over a small flat fire once, when a level that
//! shows flames is loaded, and each flame shows it from another moment. It only adds, multiplies and
//! takes square roots, so that it is the same on every computer.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

/// Cells of the air to the side and up.
pub(crate) const WIDTH: usize = 64;
pub(crate) const HEIGHT: usize = 128;
/// Pictures, which follow one another without end.
pub(crate) const PICTURES: usize = 64;
/// Cells that air goes from one picture to the next at most, for what the shader reads.
pub(crate) const FASTEST: f32 = 12.0;
const CELLS: usize = WIDTH * HEIGHT;
/// Times that the air moves for each picture.
const STEPS: usize = 2;
/// Pictures until the first flames have grown, and those in which the end melts into the start.
const WARM_UP: usize = 60;
const MELTED: usize = 8;

/// Cells that the hottest air climbs faster after each step, and how fast it leaves the fire.
const LIFT: f32 = 0.13;
const LEAVES: f32 = 1.2;
/// Heat lost in each step.
const COOLING: f32 = 0.0155;
/// How much of the small turns, which the cells smooth away, is given back.
const TURNS: f32 = 0.12;
/// Rounds that make the air keep its volume, and how far each one goes.
const ROUNDS: usize = 14;
const FARTHER: f32 = 1.7;
/// Rows of the fire, and half its width as a share of that of the air.
const BED: usize = 5;
const BED_WIDTH: f32 = 0.62;
const SOURCES: usize = 8;

/// Whirls that shake the air in each step, and the speed that the strongest ones give it.
const WHIRLS: usize = 24;
const SHAKES: f32 = 1.0;

struct Air {
    right: Vec<f32>,
    up: Vec<f32>,
    heat: Vec<f32>,
    push: Vec<f32>,
    random: u32,
    /// The heat of each part of the fire, and the one that it goes to.
    sources: [[f32; 2]; SOURCES],
}

/// Every picture as red, green, blue and opacity, from the lowest row: how hot it is, nothing, and how
/// far the air goes to the right and up until the next one.
pub(crate) fn pictures() -> Vec<Vec<u8>> {
    let mut air = Air::new();
    let mut made: Vec<Vec<[f32; 3]>> = Vec::new();
    for number in 0..WARM_UP + PICTURES + MELTED {
        (0..STEPS).for_each(|_| air.step());
        if number >= WARM_UP {
            made.push(air.picture());
        }
    }
    let after = made.split_off(PICTURES);
    for (number, (first, late)) in made.iter_mut().zip(&after).enumerate() {
        let part = (number as f32 + 0.5) / MELTED as f32;
        for (it, late) in first.iter_mut().flatten().zip(late.iter().flatten()) {
            *it = late + (*it - late) * part;
        }
    }
    let byte = |it: f32| (it.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let way = |it: f32| byte(it / FASTEST / 2.0 + 0.5);
    let pixel = |[heat, right, up]: &[f32; 3]| [byte(*heat), 0, way(*right), way(*up)];
    made.iter().map(|picture| picture.iter().flat_map(pixel).collect()).collect()
}

/// A picture of half the size, or as small as one pixel.
pub(crate) fn half(picture: &[u8], [width, height]: [usize; 2]) -> Vec<u8> {
    let (across, down) = ((width / 2).max(1), (height / 2).max(1));
    let mut small = Vec::with_capacity(across * down * 4);
    for y in 0..down {
        for x in 0..across {
            for channel in 0..4 {
                let read = |right: usize, up: usize| {
                    let (x, y) = ((x * 2 + right).min(width - 1), (y * 2 + up).min(height - 1));
                    u32::from(picture[(y * width + x) * 4 + channel])
                };
                small.push(((read(0, 0) + read(1, 0) + read(0, 1) + read(1, 1) + 2) / 4) as u8);
            }
        }
    }
    small
}

/// What a field has between its cells.
fn between(field: &[f32], x: f32, y: f32) -> f32 {
    let (x, y) = (x.clamp(0.0, (WIDTH - 1) as f32), y.clamp(0.0, (HEIGHT - 1) as f32));
    let (left, low) = ((x as usize).min(WIDTH - 2), (y as usize).min(HEIGHT - 2));
    let (across, up) = (x - left as f32, y - low as f32);
    let start = low * WIDTH + left;
    let row = |at: usize| field[at] * (1.0 - across) + field[at + 1] * across;
    row(start) * (1.0 - up) + row(start + WIDTH) * up
}

/// The cells with others to every side.
fn inner() -> impl Iterator<Item = usize> {
    (1..HEIGHT - 1).flat_map(|y| (1..WIDTH - 1).map(move |x| y * WIDTH + x))
}

impl Air {
    fn new() -> Self {
        let [right, up, heat, push] = [(); 4].map(|()| vec![0.0; CELLS]);
        Self { right, up, heat, push, random: 3, sources: [[0.5; 2]; SOURCES] }
    }

    /// From 0 to 1, with the steps of Marsaglia.
    fn chance(&mut self) -> f32 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        (self.random >> 8) as f32 / 16_777_216.0
    }

    fn step(&mut self) {
        self.burn();
        for ((up, heat), _) in self.up.iter_mut().zip(&mut self.heat).zip(0..CELLS) {
            *up += LIFT * *heat;
            *heat = (*heat - COOLING).max(0.0);
        }
        self.shake();
        self.turn();
        self.keep_volume();
        self.carry();
    }

    /// The fire below, which is never the same.
    fn burn(&mut self) {
        for index in 0..SOURCES {
            let (next, changes) = (self.chance(), self.chance() < 0.06);
            let [now, goal] = &mut self.sources[index];
            if changes {
                *goal = next;
            }
            *now += (*goal - *now) * 0.12;
        }
        for x in 0..WIDTH {
            let aside = (x as f32 + 0.5) / WIDTH as f32 * 2.0 - 1.0;
            let place = (aside + 1.0) / 2.0 * (SOURCES - 1) as f32;
            let index = (place as usize).min(SOURCES - 2);
            let part = place - index as f32;
            let part = part * part * (3.0 - 2.0 * part);
            let [first, second] = [self.sources[index][0], self.sources[index + 1][0]];
            let edge = (1.0 - aside * aside / (BED_WIDTH * BED_WIDTH)).max(0.0);
            let heat = (edge * (0.45 + 1.1 * (first + (second - first) * part))).min(1.0);
            for y in 0..BED {
                let cell = y * WIDTH + x;
                self.heat[cell] = self.heat[cell].max(heat);
                self.up[cell] = self.up[cell].max(heat * LEAVES);
            }
        }
    }

    /// Small whirls at random, as those that air has in depth, so that no flame climbs like a mushroom.
    fn shake(&mut self) {
        for _ in 0..WHIRLS {
            let x = self.chance() * WIDTH as f32;
            let y = self.chance() * HEIGHT as f32 * 0.8;
            let reach = 3.0 + self.chance() * 9.0;
            let force = (self.chance() * 2.0 - 1.0) * SHAKES;
            let near = |at: f32, most: usize| {
                let first = (at - reach).max(0.0) as usize;
                first..((at + reach) as usize + 1).min(most)
            };
            for row in near(y, HEIGHT) {
                for column in near(x, WIDTH) {
                    let (aside, above) = (column as f32 - x, row as f32 - y);
                    let part = 1.0 - (aside * aside + above * above) / (reach * reach);
                    if part > 0.0 {
                        let cell = row * WIDTH + column;
                        self.right[cell] -= above / reach * part * force;
                        self.up[cell] += aside / reach * part * force;
                    }
                }
            }
        }
    }

    /// Gives back the small turns: the confinement of vorticity of Fedkiw and others.
    fn turn(&mut self) {
        let mut turns = vec![0.0; CELLS];
        for at in inner() {
            let up = self.up[at + 1] - self.up[at - 1];
            turns[at] = (up - self.right[at + WIDTH] + self.right[at - WIDTH]) / 2.0;
        }
        for at in inner() {
            let across = turns[at + 1].abs() - turns[at - 1].abs();
            let along = turns[at + WIDTH].abs() - turns[at - WIDTH].abs();
            let strength = TURNS * turns[at] / ((across * across + along * along).sqrt() + 0.0001);
            self.right[at] += along * strength;
            self.up[at] -= across * strength;
        }
    }

    /// As much air leaves each cell as comes into it. The ground stops it, and the other sides are open.
    fn keep_volume(&mut self) {
        let (right, up, push) = (&mut self.right, &mut self.up, &mut self.push);
        let mut left = vec![0.0; CELLS];
        for at in inner() {
            left[at] = (right[at + 1] - right[at - 1] + up[at + WIDTH] - up[at - WIDTH]) / 2.0;
        }
        for _ in 0..ROUNDS {
            for odd in 0..2 {
                for y in 1..HEIGHT - 1 {
                    for at in (y * WIDTH + 1 + (y + odd) % 2..(y + 1) * WIDTH - 1).step_by(2) {
                        let around =
                            push[at - 1] + push[at + 1] + push[at - WIDTH] + push[at + WIDTH];
                        push[at] += ((around - left[at]) / 4.0 - push[at]) * FARTHER;
                    }
                }
            }
            push.copy_within(WIDTH..2 * WIDTH, 0);
        }
        for at in inner() {
            right[at] -= (push[at + 1] - push[at - 1]) / 2.0;
            up[at] -= (push[at + WIDTH] - push[at - WIDTH]) / 2.0;
        }
    }

    /// The air takes with it its heat and its own speed.
    fn carry(&mut self) {
        let moved = |field: &[f32], kept: f32| -> Vec<f32> {
            let place = |at: usize| {
                let (x, y) = ((at % WIDTH) as f32, (at / WIDTH) as f32);
                between(field, x - self.right[at], y - self.up[at]) * kept
            };
            (0..CELLS).map(place).collect()
        };
        let next = (moved(&self.right, 0.995), moved(&self.up, 0.995), moved(&self.heat, 1.0));
        (self.right, self.up, self.heat) = next;
        self.up[..WIDTH].fill(0.0);
    }

    fn picture(&self) -> Vec<[f32; 3]> {
        let steps = STEPS as f32;
        (0..CELLS).map(|at| [self.heat[at], self.right[at] * steps, self.up[at] * steps]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flames_climb_end_before_the_top_and_go_on_without_a_jump() {
        let pictures = pictures();
        assert_eq!(pictures.len(), PICTURES);
        let hot = |picture: &[u8], row: usize| {
            let row = &picture[row * WIDTH * 4..(row + 1) * WIDTH * 4];
            row.iter().step_by(4).filter(|heat| **heat > 80).count()
        };
        let share = |row| pictures.iter().filter(|it| hot(it, row) > 0).count();
        assert_eq!(share(HEIGHT / 4), PICTURES);
        assert!((1..PICTURES).contains(&share(HEIGHT * 5 / 8)), "{}", share(HEIGHT * 5 / 8));
        assert_eq!(share(HEIGHT - 2), 0);
        let differ = |a: &[u8], b: &[u8]| {
            a.iter().zip(b).step_by(4).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>()
        };
        let steps = pictures.windows(2).map(|two| differ(&two[0], &two[1]));
        let last = differ(&pictures[PICTURES - 1], &pictures[0]);
        assert!(last <= steps.max().unwrap(), "{last}");
    }

    #[test]
    fn flames_are_the_same_on_every_computer() {
        // FNV-1a. Another number means that every game with flames looks different.
        let mix = |sum: u64, it: &u8| (sum ^ u64::from(*it)).wrapping_mul(0x0100_0000_01b3);
        let sum = pictures().iter().flatten().fold(0xcbf2_9ce4_8422_2325, mix);
        assert_eq!(sum, 15_374_308_189_540_453_802);
    }

    #[test]
    fn a_smaller_picture_has_the_mean() {
        let picture = [[0; 4], [100; 4], [200; 4], [100; 4]].concat();
        assert_eq!(half(&picture, [2, 2]), [100; 4]);
        assert_eq!(half(&picture, [1, 4]), [[50; 4], [150; 4]].concat());
    }
}
