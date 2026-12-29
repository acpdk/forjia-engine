use std::f32::consts::TAU;
use std::fmt;

use glam::{Quat, Vec3};

use crate::program::{OUTPUTS, Program, Random};

/// Rays for the right answer of each place.
const RAYS: usize = 4096;
/// Degrees that a surface turns, and the part that it gets rougher, to see whether a formula flickers.
const TURN: f32 = 2.0;
const ROUGHER: f32 = 0.02;
/// What the largest mistake and the change of the mistake in one turn weigh next to the mean mistake.
const LARGEST: f32 = 0.1;
const FLICKER: f32 = 3.0;

/// What a formula knows of a surface.
#[derive(Clone, Copy)]
struct Place {
    roughness: f32,
    to_eye: f32,
    /// How much the normal and the direction of a mirror look up.
    normal_up: f32,
    mirror_up: f32,
}

/// Levels of a screen, from 0 to 255.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Score {
    /// What the search makes smaller.
    pub(crate) whole: f32,
    pub(crate) mean: f32,
    pub(crate) largest: f32,
    pub(crate) flicker: f32,
}

impl fmt::Display for Score {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { whole, mean, largest, flicker } = self;
        write!(to, "whole {whole:6.2} mean {mean:6.2} largest {largest:6.1} flicker {flicker:5.2}")
    }
}

pub(crate) struct Target {
    pub(crate) names: Vec<&'static str>,
    pub(crate) inputs: Vec<Vec<f32>>,
    cases: Vec<Case>,
    is_sky: bool,
    /// What `mistakes` multiplies the change of a mistake by.
    flicker: f32,
}

/// A material or a sky, in which every place is judged.
struct Case {
    /// A material: what it reflects from the front, the light and its matt colour. A sky: its three lights.
    is: [f32; 3],
    right: Vec<f32>,
    /// Levels for each unit of light, where the right light is.
    slope: Vec<f32>,
    share: Vec<f32>,
    /// From pictures: the light that is there anyway, and what each output multiplies.
    parts: Option<[Vec<f32>; 3]>,
}

impl Target {
    pub(crate) fn new(name: &str, is_unseen: bool) -> Self {
        let is_sky = name == "sky";
        let mut random = Random::new(if is_unseen { 77 } else { 5 });
        let count = if is_sky { 1000 } else { 320 };
        let mut places = Vec::new();
        let mut turned = Vec::new();
        for _ in 0..count {
            let roughness = 0.05 + 0.95 * random.part();
            let around = |random: &mut Random| {
                let (z, turn) = (random.part() * 2.0 - 1.0, random.part() * TAU);
                let flat = (1.0 - z * z).sqrt();
                Vec3::new(flat * turn.cos(), z, flat * turn.sin())
            };
            let (eye, normal) = loop {
                let (eye, normal) = (around(&mut random), around(&mut random));
                if eye.dot(normal) > 0.01 {
                    break (eye, normal);
                }
            };
            let turn = Quat::from_axis_angle(around(&mut random), TURN.to_radians());
            let rougher = (roughness + (random.part() * 2.0 - 1.0) * ROUGHER).clamp(0.05, 1.0);
            places.push((eye, normal, roughness));
            turned.push((eye, turn * normal, rougher));
        }
        // The second half is the first one after a turn.
        places.extend(turned);
        let chunk = places.len().div_ceil(4);
        let found: Vec<(Place, [[f32; 3]; 2])> = std::thread::scope(|scope| {
            let parts = places.chunks(chunk);
            let work: Vec<_> = parts
                .map(|part| {
                    scope.spawn(move || part.iter().map(|it| right(*it)).collect::<Vec<_>>())
                })
                .collect();
            work.into_iter().flat_map(|it| it.join().unwrap()).collect()
        });
        let column = |of: fn(&Place) -> f32| found.iter().map(|it| of(&it.0)).collect::<Vec<f32>>();
        let mut names = vec!["roughness", "to_eye"];
        let mut inputs = vec![column(|it| it.roughness), column(|it| it.to_eye)];
        if is_sky {
            names.extend(["mirror_up", "normal_up"]);
            inputs.extend([column(|it| it.mirror_up), column(|it| it.normal_up)]);
        }
        let is: &[[f32; 3]] = match (is_sky, is_unseen) {
            // Stone and metals: what they reflect from the front, the light, and their matt colour.
            (false, false) => &[[0.04, 0.6, 0.15], [0.5, 0.6, 0.0], [0.95, 0.6, 0.0]],
            (false, true) => &[[0.04, 0.9, 0.4], [0.3, 0.4, 0.0], [0.8, 0.8, 0.0]],
            // Light of the ground, the horizon and the top.
            (true, false) => {
                &[[0.27, 0.74, 0.36], [0.3, 0.9, 0.16], [0.06, 0.5, 0.1], [0.5, 0.3, 0.6]]
            }
            (true, true) => &[[0.15, 0.6, 0.8], [0.02, 0.8, 0.25], [0.4, 0.95, 0.3]],
        };
        let cases = is.iter().map(|is| {
            let light = |(_, parts): &(Place, [[f32; 3]; 2])| {
                let all = |part: &[f32; 3]| part.iter().sum::<f32>();
                if is_sky {
                    (0..3).map(|it| (parts[0][it] + parts[1][it]) * is[it]).sum::<f32>()
                } else {
                    (all(&parts[0]) * is[0] + all(&parts[1]) + is[2]) * is[1]
                }
            };
            let right: Vec<f32> = found.iter().map(light).collect();
            let slope = right.iter().map(|it| {
                255.0 * if *it <= 0.0031 { 12.92 } else { 1.055 / 2.4 * it.powf(1.0 / 2.4 - 1.0) }
            });
            let share = found.iter().map(|it| it.1.iter().flatten().sum());
            Case { is: *is, slope: slope.collect(), share: share.collect(), right, parts: None }
        });
        Self { names, inputs, cases: cases.collect(), is_sky, flicker: FLICKER }
    }

    /// From the pixels of pictures that the judge has seen: a file with how many inputs and pixels there
    /// are, and then the column of each number: the inputs, the light that is there anyway, what the first
    /// and the second output multiply, and the right light. The second half is beside the first one.
    pub(crate) fn from_pictures(path: &str, names: Vec<&'static str>) -> Self {
        let bytes = std::fs::read(path).unwrap();
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let (inputs, count) = (word(0), word(4));
        let numbers: Vec<f32> =
            bytes[8..].as_chunks::<4>().0.iter().map(|it| f32::from_le_bytes(*it)).collect();
        let column = |at: usize| numbers[at * count..(at + 1) * count].to_vec();
        let cases = (0..3).map(|color| {
            let [base, first, second, right] = [0, 3, 6, 9].map(|it| column(inputs + it + color));
            let slope =
                right.iter().map(|it| 255.0 * 1.055 / 2.4 * it.max(0.02).powf(1.0 / 2.4 - 1.0));
            let slope = slope.collect();
            Case {
                is: [0.0; 3],
                slope,
                share: Vec::new(),
                right,
                parts: Some([base, first, second]),
            }
        });
        // The noise of the right light changes from one pixel to the next one too.
        Self {
            names,
            inputs: (0..inputs).map(column).collect(),
            cases: cases.collect(),
            is_sky: false,
            flicker: 0.5,
        }
    }

    /// The mistakes of every place in levels, and then how much they change after a turn.
    fn mistakes(&self, says: &[Vec<f32>; OUTPUTS]) -> Vec<f32> {
        let count = says[0].len();
        let half = count / 2;
        let mut all = Vec::with_capacity(self.cases.len() * (count + half));
        for case in &self.cases {
            let start = all.len();
            for at in 0..count {
                let (a, b) = (says[0][at], says[1][at]);
                let [x, y, z] = case.is;
                let light = if let Some([base, first, second]) = &case.parts {
                    (base[at] + a * first[at] + b * second[at]).min(1.0)
                } else if self.is_sky {
                    let (a, b) = (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
                    let above = y + (z - y) * b;
                    (x + (above - x) * a) * case.share[at]
                } else {
                    (a * x + b + z) * y
                };
                all.push((light - case.right[at]) * case.slope[at]);
            }
            for at in 0..half {
                all.push((all[start + at] - all[start + half + at]) * self.flicker);
            }
        }
        all
    }

    pub(crate) fn score(&self, says: &[Vec<f32>; OUTPUTS]) -> Score {
        let count = says[0].len();
        let mistakes = self.mistakes(says);
        let (mut mean, mut flicker, mut largest) = (0.0, 0.0, 0.0_f32);
        for case in mistakes.chunks(count + count / 2) {
            mean += case[..count].iter().map(|it| it * it).sum::<f32>() / count as f32;
            flicker += case[count..].iter().map(|it| it * it).sum::<f32>() / (count / 2) as f32;
            largest = case[..count].iter().fold(largest, |most, it| most.max(it.abs()));
        }
        let cases = self.cases.len() as f32;
        let (mean, flicker) = ((mean / cases).sqrt(), (flicker / cases).sqrt());
        // The largest mistake in a picture is noise of the right light.
        let whole =
            mean + flicker + if self.cases[0].parts.is_some() { 0.0 } else { LARGEST * largest };
        Score { whole, mean, largest, flicker: flicker / self.flicker }
    }

    /// Tunes the numbers of a formula, as Levenberg and Marquardt do.
    pub(crate) fn tune(&self, program: &mut Program, steps: usize) {
        let count = program.numbers().len();
        if count == 0 {
            return;
        }
        let mut now = self.mistakes(&program.run(&self.inputs));
        let square = |it: &[f32]| it.iter().map(|it| f64::from(it * it)).sum::<f64>();
        let mut error = square(&now);
        let mut damp = 0.01_f64;
        for _ in 0..steps {
            let slopes: Vec<Vec<f32>> = (0..count)
                .map(|at| {
                    let mut moved = program.clone();
                    let mut numbers = moved.numbers();
                    let step = numbers[at].abs().max(0.1) * 0.002;
                    *numbers[at] += step;
                    let there = self.mistakes(&moved.run(&self.inputs));
                    there.iter().zip(&now).map(|(a, b)| (a - b) / step).collect()
                })
                .collect();
            let dot =
                |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| f64::from(a * b)).sum::<f64>();
            let mut table: Vec<Vec<f64>> = slopes
                .iter()
                .map(|a| {
                    let row = slopes.iter().map(|b| dot(a, b));
                    row.chain([-dot(a, &now)]).collect()
                })
                .collect();
            for at in 0..count {
                table[at][at] = table[at][at] * (1.0 + damp) + 1e-6;
            }
            let Some(change) = solve(table) else { return };
            let mut moved = program.clone();
            for (number, change) in moved.numbers().into_iter().zip(change) {
                *number += change as f32;
            }
            let there = self.mistakes(&moved.run(&self.inputs));
            let found = square(&there);
            if found < error {
                let is_little = found > error * 0.999;
                (*program, now, error) = (moved, there, found);
                damp *= 0.2;
                if is_little {
                    return;
                }
            } else {
                damp *= 10.0;
            }
        }
    }

    /// What is used today, in the engine and in others.
    pub(crate) fn known(&self) -> Vec<(&'static str, [Vec<f32>; OUTPUTS])> {
        let each = |says: &dyn Fn(&[f32]) -> [f32; 2]| {
            let mut out = [Vec::new(), Vec::new()];
            for at in 0..self.inputs[0].len() {
                let place: Vec<f32> = self.inputs.iter().map(|it| it[at]).collect();
                let [a, b] = says(&place);
                out[0].push(a);
                out[1].push(b);
            }
            out
        };
        if self.cases[0].parts.is_some() {
            let [nothing, all] = [0.0, 1.0].map(|it| each(&|_| [it, 0.0]));
            return if self.names[0] == "contact" {
                vec![("engine", all), ("no shade", nothing)]
            } else {
                let engine = |it: &[f32]| [it[0], 0.0];
                vec![
                    ("engine, about", each(&engine)),
                    ("only the sky", nothing),
                    ("only around", all),
                ]
            };
        }
        if self.is_sky {
            let engine = |it: &[f32]| {
                let (width, up) = (it[0], it[2]);
                let height = up.clamp(0.0, 1.0);
                let climb = height.sqrt() * (1.0 - width) + (0.6 + 0.2 * height) * width;
                [(0.5 + up / (2.0 * width.max(0.01))).clamp(0.0, 1.0), climb]
            };
            return vec![("engine", each(&engine))];
        }
        let karis = |it: &[f32]| {
            let (r, to_eye) = (it[0], it[1]);
            let [x, y, z, w] = [1.0 - r, 0.0425 - 0.0275 * r, 1.04 - 0.572 * r, 0.022 * r - 0.04];
            let a = (x * x).min((-9.28 * to_eye).exp2()) * x + y;
            [-1.04 * a + z, 1.04 * a + w]
        };
        // The two of Krzysztof Narkowicz (2014), whose gloss is 1 - sqrt(roughness).
        let lazarov = |it: &[f32]| {
            let gloss = 1.0 - it[0].sqrt();
            let least = (1.548 * gloss - 0.2511).min((-7.672 * it[1]).exp2());
            let bias = (0.5745 * gloss + 0.5753) * least - 0.02397 * gloss - 0.02066;
            let bias = bias.clamp(0.0, 1.0);
            [(1.301 * gloss + 0.4755).clamp(0.0, 1.0) - bias, bias]
        };
        let polynomial = |it: &[f32]| {
            let (x, y) = (1.0 - it[0].sqrt(), it[1]);
            let of_eye = 0.9903 + y * (-4.853 + y * (8.404 - 5.069 * y));
            let bias = (x * (1.895 * x - 0.1688)).min(of_eye).clamp(0.0, 1.0);
            let all = 0.6045 + 1.699 * x - 0.5228 * y - 3.603 * x * x
                + 1.404 * x * y
                + 0.1939 * y * y
                + 2.661 * x * x * x;
            [all.clamp(0.0, 1.0) - bias, bias]
        };
        // `reflected_share` of `model.wgsl`: found here with 14 instructions, and then put in order.
        let engine = |it: &[f32]| {
            let (r, to_eye) = (it[0], it[1]);
            let bend = (0.7228 * to_eye - 2.1421) * to_eye + 0.4598 * r + 1.9055;
            let turned = 0.7664 * to_eye + 1.2595 * r - 1.3392;
            let edge = ((0.4252 - to_eye) * turned.min(-0.3855) - 0.0753).min(-0.0104);
            [(bend * to_eye - 0.3458) * (1.5446 - 2.299 * r) + 0.7357, turned * edge]
        };
        vec![
            ("engine", each(&engine)),
            ("Karis, the engine before", each(&karis)),
            ("Narkowicz, as Lazarov", each(&lazarov)),
            ("Narkowicz, polynomial", each(&polynomial)),
        ]
    }
}

/// The answer of a system of equations, whose right side is the last number of each row.
fn solve(mut table: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let count = table.len();
    for at in 0..count {
        let best =
            (at..count).max_by(|a, b| table[*a][at].abs().total_cmp(&table[*b][at].abs()))?;
        table.swap(at, best);
        if table[at][at].abs() < 1e-12 || !table[at][at].is_finite() {
            return None;
        }
        let row = table[at].clone();
        for (other, line) in table.iter_mut().enumerate() {
            if other != at {
                let part = line[at] / row[at];
                line.iter_mut().zip(&row).for_each(|(it, from)| *it -= part * from);
            }
        }
    }
    Some((0..count).map(|at| table[at][count] / table[at][at]).collect())
}

/// The share of the light of the ground, the horizon and the top of the sky that a surface reflects,
/// first the part that the colour of a metal multiplies and then the rest. It follows the rays that
/// `Surface` of the judge describes: GGX with the height-correlated Smith term.
fn right((eye, normal, roughness): (Vec3, Vec3, f32)) -> (Place, [[f32; 3]; 2]) {
    let to_eye = eye.dot(normal).clamp(0.001, 1.0);
    let (across, up) = normal.any_orthonormal_pair();
    let a = roughness * roughness;
    let a2 = a * a;
    let local = Vec3::new(eye.dot(across), eye.dot(up), to_eye);
    let view = Vec3::new(local.x * a, local.y * a, local.z).normalize();
    let first = Vec3::new(-view.y, view.x, 0.0).normalize_or(Vec3::X);
    let second = view.cross(first);
    let mut parts = [[0.0_f64; 3]; 2];
    for ray in 0..RAYS {
        let part = (ray as f64 + 0.5) / RAYS as f64;
        let angle = (ray as f64 * 0.618_033_988_749_895).fract() as f32 * TAU;
        let radius = (part as f32).sqrt();
        let x = radius * angle.cos();
        let share = 0.5 * (1.0 + view.z);
        let y = (1.0 - share) * (1.0 - x * x).max(0.0).sqrt() + share * radius * angle.sin();
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        let half = first * x + second * y + view * z;
        let half = Vec3::new(half.x * a, half.y * a, half.z.max(1e-6)).normalize();
        let facing = local.dot(half);
        let toward = half * (2.0 * facing) - local;
        if toward.z <= 0.0 {
            continue;
        }
        let of_eye = (a2 + (1.0 - a2) * to_eye * to_eye).sqrt();
        let of_light = (a2 + (1.0 - a2) * toward.z * toward.z).sqrt();
        let sent = toward.z * (to_eye + of_eye) / (toward.z * of_eye + to_eye * of_light);
        let grazing = (1.0 - facing.clamp(0.0, 1.0)).powi(5);
        let height = toward.x * across.y + toward.y * up.y + toward.z * normal.y;
        let above = (0.5 + height / 0.02).clamp(0.0, 1.0);
        let climb = height.clamp(0.0, 1.0).sqrt();
        let weights = [1.0 - above, above * (1.0 - climb), above * climb];
        for (at, weight) in weights.into_iter().enumerate() {
            parts[0][at] += f64::from(sent * (1.0 - grazing) * weight) / RAYS as f64;
            parts[1][at] += f64::from(sent * grazing * weight) / RAYS as f64;
        }
    }
    let mirror = normal * (2.0 * to_eye) - eye;
    let place = Place { roughness, to_eye, normal_up: normal.y, mirror_up: mirror.y };
    (place, parts.map(|it| it.map(|it| it as f32)))
}
