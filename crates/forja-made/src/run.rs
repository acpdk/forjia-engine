//! Does the work of a graph in the processor, for many places at once. The numbers are the same on
//! every platform: sines and powers come from `libm`, and the rest is exact by the rules of floats.

use crate::graph::{CELLS_MEAN, Graph, INPUTS, Id, One, Op, Two};

/// Places computed together.
pub(crate) const LANES: usize = 64;
pub(crate) type Lane = [f32; LANES];

pub(crate) fn one(op: One, a: f32) -> f32 {
    match op {
        One::Neg => -a,
        One::Abs => a.abs(),
        One::Floor => below(a),
        One::Sqrt => a.max(0.0).sqrt(),
        One::Sin => libm::sinf(a),
        One::Cos => libm::cosf(a),
        One::Exp => libm::expf(a),
        One::Log => libm::logf(a.max(1e-30)),
    }
}

pub(crate) fn two(op: Two, a: f32, b: f32) -> f32 {
    match op {
        Two::Add => a + b,
        Two::Sub => a - b,
        Two::Mul => a * b,
        Two::Div => a / b,
        Two::Min => a.min(b),
        Two::Max => a.max(b),
        Two::Pow => libm::powf(a.max(0.0), b),
        Two::Atan2 => libm::atan2f(a, b),
        Two::Less => f32::from(u8::from(a < b)),
    }
}

/// Mixes the numbers of a cell. The same as `made_mix` in `made.wgsl`.
#[inline(always)]
fn mix_bits(x: i32, y: i32, z: i32) -> u32 {
    let mut it = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    it = (it ^ (it >> 15)).wrapping_mul(0x2c1b_3c6d);
    it = (it ^ (it >> 12)).wrapping_mul(0x297a_2d39);
    it ^ (it >> 15)
}

#[inline(always)]
fn tenth(bits: u32, from: u32) -> f32 {
    ((bits >> from) & 1023) as f32 * (1.0 / 1023.0)
}

/// The whole number below. Every processor adds like this, and only some know how to round down.
#[inline(always)]
fn below(it: f32) -> f32 {
    /// So large that no float near it has a fraction.
    const LARGE: f32 = 12_582_912.0;
    let near = (it + LARGE) - LARGE;
    near - f32::from(u8::from(near > it))
}

/// The number that `below` found, as a whole one.
#[inline(always)]
fn whole(it: f32) -> i32 {
    ((it + 12_582_912.0).to_bits() as i32).wrapping_sub(0x4b40_0000)
}

/// Cells after which noise starts again, so that the graphics card can keep it in a small texture.
pub(crate) const PERIOD: i32 = 16;

/// Noise of slopes and its own slopes, times how much of it is left.
fn noise_lanes([x, y, z]: [&Lane; 3], left: &Lane, out: &mut [Lane]) {
    let curve = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let change = |t: f32| 30.0 * t * t * (t * (t - 2.0) + 1.0);
    let mut cell = [[0_i32; LANES]; 3];
    let mut f = [[0.0; LANES]; 3];
    let mut u = [[0.0; LANES]; 3];
    let mut d = [[0.0; LANES]; 3];
    for (axis, at) in [x, y, z].into_iter().enumerate() {
        for lane in 0..LANES {
            let base = below(at[lane]);
            cell[axis][lane] = whole(base);
            let part = at[lane] - base;
            f[axis][lane] = part;
            u[axis][lane] = curve(part);
            d[axis][lane] = change(part);
        }
    }
    let mut sum = [[0.0; LANES]; 4];
    let last = PERIOD - 1;
    for corner in 0..8 {
        let step = [corner & 1, (corner >> 1) & 1, corner >> 2];
        let [ax, ay, az] = step.map(|it| it as f32);
        let [sx, sy, sz] = [ax, ay, az].map(|it| 2.0 * it - 1.0);
        for lane in 0..LANES {
            let at = |axis: usize| cell[axis][lane].wrapping_add(step[axis]) & last;
            let bits = mix_bits(at(0), at(1), at(2));
            let gx = tenth(bits, 0) * 2.0 - 1.0;
            let gy = tenth(bits, 10) * 2.0 - 1.0;
            let gz = tenth(bits, 20) * 2.0 - 1.0;
            let value = gx * (f[0][lane] - ax) + gy * (f[1][lane] - ay) + gz * (f[2][lane] - az);
            let wx = 1.0 - ax + sx * u[0][lane];
            let wy = 1.0 - ay + sy * u[1][lane];
            let wz = 1.0 - az + sz * u[2][lane];
            let all = wx * wy * wz;
            sum[0][lane] += value * all;
            sum[1][lane] += gx * all + value * sx * d[0][lane] * wy * wz;
            sum[2][lane] += gy * all + value * sy * d[1][lane] * wx * wz;
            sum[3][lane] += gz * all + value * sz * d[2][lane] * wx * wy;
        }
    }
    for (out, sum) in out.iter_mut().zip(&sum) {
        for lane in 0..LANES {
            out[lane] = sum[lane] * (1.5 * left[lane]);
        }
    }
}

/// The noise of one place.
pub(crate) fn noise(at: [f32; 3]) -> [f32; 4] {
    let [x, y, z] = at.map(|it| [it; LANES]);
    let mut out = [[0.0; LANES]; 4];
    noise_lanes([&x, &y, &z], &[1.0; LANES], &mut out);
    out.map(|it| it[0])
}

/// The nearest of the points spread in space, one in each cell: how far it is, how far the border with
/// the next one is, a number of its own, the slopes of both, and where it is. The same as
/// `made_cells` in `made.wgsl`.
fn cells(at: [f32; 3]) -> [f32; 12] {
    let base = at.map(below);
    let inside = [0, 1, 2].map(|it| at[it] - base[it]);
    let cell = base.map(whole);
    // Where the point of each cell around is, from here. Four at a time, so one is repeated.
    let mut away = [[0.0; 28]; 3];
    let mut square = [0.0; 28];
    let around = &AROUND;
    for index in 0..28 {
        let at = |axis: usize| cell[axis].wrapping_add(around[axis][index]);
        let bits = mix_bits(at(0), at(1), at(2));
        let point = |axis: usize, from: u32| {
            around[axis][index] as f32 + (0.1 + 0.8 * tenth(bits, from)) - inside[axis]
        };
        let (x, y, z) = (point(0, 0), point(1, 10), point(2, 20));
        away[0][index] = x;
        away[1][index] = y;
        away[2][index] = z;
        square[index] = x * x + y * y + z * z;
    }
    let mut which = 0;
    for index in 1..27 {
        if square[index] < square[which] {
            which = index;
        }
    }
    let nearest = square[which];
    let first = [0, 1, 2].map(|axis| away[axis][which]);
    // The border with another point is in the middle of both.
    let mut border = [0.0; 28];
    for index in 0..28 {
        let across = |axis: usize| away[axis][index] - first[axis];
        let (x, y, z) = (across(0), across(1), across(2));
        let long = (x * x + y * y + z * z).max(1e-6).sqrt();
        border[index] = (square[index] - nearest) * 0.5 / long;
    }
    border[which] = f32::INFINITY;
    let mut second = usize::from(which == 0);
    for index in 0..27 {
        if border[index] < border[second] {
            second = index;
        }
    }
    let across = [0, 1, 2].map(|axis| away[axis][second] - first[axis]);
    let long = (across[0] * across[0] + across[1] * across[1] + across[2] * across[2]).max(1e-6);
    let toward = across.map(|it| it / long.sqrt());
    let far = nearest.sqrt();
    let safe = far.max(1e-4);
    let own = [0, 1, 2].map(|axis| cell[axis].wrapping_add(around[axis][which]).wrapping_add(71));
    let name = tenth(mix_bits(own[0], own[1], own[2]), 7);
    let slope = first.map(|it| -it / safe);
    let place = [0, 1, 2].map(|it| at[it] + first[it]);
    [
        far,
        border[second],
        name,
        slope[0],
        slope[1],
        slope[2],
        -toward[0],
        -toward[1],
        -toward[2],
        place[0],
        place[1],
        place[2],
    ]
}

/// The steps along each axis to the cells around one, and the first again.
const AROUND: [[i32; 28]; 3] = {
    let mut all = [[-1; 28]; 3];
    let mut index = 0;
    while index < 27 {
        all[0][index] = index as i32 % 3 - 1;
        all[1][index] = index as i32 / 3 % 3 - 1;
        all[2][index] = index as i32 / 9 - 1;
        index += 1;
    }
    all
};

pub(crate) fn hash([x, y, z]: [f32; 3]) -> f32 {
    // A little more than a half, because what should be whole may be just under it.
    let whole = |it: f32| (it * 16.0 + 0.5).floor() as i32;
    let bits = mix_bits(whole(x), whole(y), whole(z));
    (bits >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// The work of a graph in order, with where each result goes.
#[derive(Clone, Debug)]
pub(crate) struct Tape {
    steps: Vec<(Op, usize)>,
    /// Where each output is.
    outputs: Vec<usize>,
    slots: usize,
}

impl Tape {
    pub(crate) fn new(graph: &Graph, outputs: &[Id]) -> Self {
        let wanted = graph.reached(outputs);
        let mut last = vec![0; graph.ops.len()];
        for (index, op) in graph.ops.iter().enumerate().filter(|(index, _)| wanted[*index]) {
            for input in Graph::inputs_of(*op) {
                last[input as usize] = index;
                // A part lives in the slots of what it is a part of.
                if let Op::Part(of, _) = graph.ops[input as usize] {
                    last[of as usize] = index;
                }
            }
        }
        for output in outputs {
            last[*output as usize] = usize::MAX;
            if let Op::Part(of, _) = graph.ops[*output as usize] {
                last[of as usize] = usize::MAX;
            }
        }
        let mut place = vec![0_usize; graph.ops.len()];
        let mut free: [Vec<usize>; 3] = Default::default();
        let sizes = [1, 4, 12];
        let mut slots = 0;
        let mut ending: Vec<Vec<Id>> = vec![Vec::new(); graph.ops.len()];
        let mut steps = Vec::new();
        for (index, op) in graph.ops.iter().enumerate().filter(|(index, _)| wanted[*index]) {
            if let Op::Part(of, part) = op {
                place[index] = place[*of as usize] + usize::from(*part);
                continue;
            }
            let kind = match op {
                Op::Noise(..) => 1,
                Op::Cells(..) => 2,
                _ => 0,
            };
            place[index] = free[kind].pop().unwrap_or_else(|| {
                slots += sizes[kind];
                slots - sizes[kind]
            });
            let input = |id: Id| place[id as usize] as Id;
            let placed = match *op {
                Op::Const(_) | Op::Input(_) | Op::Part(..) => *op,
                Op::One(op, a) => Op::One(op, input(a)),
                Op::Two(op, a, b) => Op::Two(op, input(a), input(b)),
                Op::Select(a, b, c) => Op::Select(input(a), input(b), input(c)),
                Op::Smooth(a, b, c) => Op::Smooth(input(a), input(b), input(c)),
                Op::Noise(at, left) => Op::Noise(at.map(input), input(left)),
                Op::Cells(at, left) => Op::Cells(at.map(input), input(left)),
                Op::Hash(at) => Op::Hash(at.map(input)),
            };
            steps.push((placed, place[index]));
            if last[index] < usize::MAX {
                let end = last[index].max(index);
                ending[end].push(index as Id);
            }
            for id in std::mem::take(&mut ending[index]) {
                let kind = match graph.ops[id as usize] {
                    Op::Noise(..) => 1,
                    Op::Cells(..) => 2,
                    _ => 0,
                };
                free[kind].push(place[id as usize]);
            }
        }
        let outputs = outputs.iter().map(|it| place[*it as usize]).collect();
        Self { steps, outputs, slots }
    }

    /// Computes every output for each lane; `slots` is memory kept from one time to the next.
    pub(crate) fn run(&self, inputs: &[Lane; INPUTS], slots: &mut Vec<Lane>) {
        slots.resize(self.slots.max(1), [0.0; LANES]);
        for (op, to) in &self.steps {
            let get = |slots: &[Lane], id: Id| slots[id as usize];
            match *op {
                Op::Const(bits) => slots[*to] = [f32::from_bits(bits); LANES],
                Op::Input(it) => slots[*to] = inputs[usize::from(it)],
                Op::One(op, a) => {
                    let mut a = get(slots, a);
                    match op {
                        One::Neg => a.iter_mut().for_each(|it| *it = -*it),
                        One::Abs => a.iter_mut().for_each(|it| *it = it.abs()),
                        One::Floor => a.iter_mut().for_each(|it| *it = below(*it)),
                        One::Sqrt => a.iter_mut().for_each(|it| *it = it.max(0.0).sqrt()),
                        _ => a.iter_mut().for_each(|it| *it = one(op, *it)),
                    }
                    slots[*to] = a;
                }
                Op::Two(op, a, b) => {
                    let (mut a, b) = (get(slots, a), get(slots, b));
                    let pairs = a.iter_mut().zip(&b);
                    match op {
                        Two::Add => pairs.for_each(|(a, b)| *a += b),
                        Two::Sub => pairs.for_each(|(a, b)| *a -= b),
                        Two::Mul => pairs.for_each(|(a, b)| *a *= b),
                        Two::Div => pairs.for_each(|(a, b)| *a /= b),
                        Two::Min => pairs.for_each(|(a, b)| *a = if *a < *b { *a } else { *b }),
                        Two::Max => pairs.for_each(|(a, b)| *a = if *a > *b { *a } else { *b }),
                        Two::Less => pairs.for_each(|(a, b)| *a = f32::from(u8::from(*a < *b))),
                        _ => pairs.for_each(|(a, b)| *a = two(op, *a, *b)),
                    }
                    slots[*to] = a;
                }
                Op::Select(c, a, b) => {
                    let (c, a, mut b) = (get(slots, c), get(slots, a), get(slots, b));
                    for ((b, a), c) in b.iter_mut().zip(&a).zip(&c) {
                        *b = if *c > 0.5 { *a } else { *b };
                    }
                    slots[*to] = b;
                }
                Op::Hash(at) => {
                    let [x, y, z] = at.map(|it| get(slots, it));
                    for (lane, out) in slots[*to].iter_mut().enumerate() {
                        *out = hash([x[lane], y[lane], z[lane]]);
                    }
                }
                Op::Noise(at, left) => {
                    let [x, y, z] = at.map(|it| get(slots, it));
                    let left = get(slots, left);
                    let out = &mut slots[*to..*to + 4];
                    if left.iter().any(|it| *it > 0.0) {
                        noise_lanes([&x, &y, &z], &left, out);
                    } else {
                        out.fill([0.0; LANES]);
                    }
                }
                Op::Cells(at, left) => {
                    let [x, y, z] = at.map(|it| get(slots, it));
                    let left = get(slots, left);
                    for lane in 0..LANES {
                        let found = if left[lane] > 0.0 {
                            cells([x[lane], y[lane], z[lane]])
                        } else {
                            CELLS_MEAN
                        };
                        for (part, it) in found.into_iter().enumerate() {
                            let mean = CELLS_MEAN[part];
                            let share = if part < 9 { left[lane] } else { 1.0 };
                            slots[*to + part][lane] = mean + (it - mean) * share;
                        }
                    }
                }
                Op::Smooth(..) | Op::Part(..) => {}
            }
        }
    }

    pub(crate) fn output<'a>(&self, slots: &'a [Lane], index: usize) -> &'a Lane {
        &slots[self.outputs[index]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spread_of_noise_and_cells_is_the_one_that_filters_use() {
        let at = |i: usize| [i as f32 * 0.377, i as f32 * 0.713 + 9.1, i as f32 * 0.129 - 40.0];
        let count = 40_000;
        let mut most = [0.0_f32; 2];
        let (mut n, mut m, mut c) = ([0.0_f64; 4], [0.0_f64; 12], [0.0_f64; 12]);
        for i in 0..count {
            let it = noise(at(i));
            most = [most[0].max(it[0].abs()), most[1].max(it[1].abs())];
            it.iter().zip(&mut n).for_each(|(a, b)| *b += f64::from(a * a));
            for (k, it) in cells(at(i)).into_iter().enumerate().take(9) {
                m[k] += f64::from(it);
                c[k] += f64::from(it * it);
            }
        }
        let count = count as f64;
        let noise = n.map(|it| (it / count).sqrt());
        let mean = m.map(|it| it / count);
        let spread: Vec<_> = c.iter().zip(mean).map(|(c, m)| (c / count - m * m).sqrt()).collect();
        println!("most {most:?}\nnoise {noise:?}\nmean {mean:?}\nspread {spread:?}");
        for (a, b) in noise.iter().zip(crate::graph::NOISE_SPREAD) {
            assert!((a - f64::from(b)).abs() < 0.05, "{a} {b}");
        }
        for k in 0..9 {
            assert!((mean[k] - f64::from(CELLS_MEAN[k])).abs() < 0.04, "{k}");
            assert!((spread[k] - f64::from(crate::graph::CELLS_SPREAD[k])).abs() < 0.05, "{k}");
        }
    }

    #[test]
    fn slopes_are_those_of_the_noise() {
        let at = [3.3, -1.7, 12.45];
        let here = noise(at);
        for axis in 0..3 {
            let mut near = at;
            near[axis] += 0.001;
            assert!(((noise(near)[0] - here[0]) / 0.001 - here[axis + 1]).abs() < 0.02);
        }
    }
}
