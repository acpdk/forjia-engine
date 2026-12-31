use glam::{IVec3, Vec3, Vec4};

use crate::cubes::{Cubes, Read};

/// Sides that each sample looks at: its own, and four that lean from it, so that relief is right too.
pub(crate) const SIDES: usize = 5;
const SIDE_COUNTS: [f32; SIDES] = [1.0, 0.2, 0.2, 0.2, 0.2];
/// How much what the air says, and what the places beside say, count next to one sample.
const AIR: f32 = 0.05;
const BESIDE: f32 = 0.05;
/// Keeps in its place what nothing else holds.
const HOLD: f32 = 1e-5;
/// The part of the mean light that no eye tells from none.
const DARK: f32 = 0.003;
/// The part of the mean light that is added to a dark one to say how wrong it looks.
const FLOOR: f32 = 0.05;
/// Steps to fill what no sample reads from what is beside it.
const FILLS: u32 = 4;

pub(crate) fn sides(normal: Vec3) -> [Vec3; SIDES] {
    let (across, up) = normal.any_orthonormal_pair();
    let lean = |side: Vec3| normal * 0.8 + side * 0.6;
    [normal, lean(across), lean(-across), lean(up), lean(-up)]
}

/// How much a mistake in a light counts: the eye sees the same part of a dark one as of a bright one.
pub(crate) fn counts(light: f32, mean: f32) -> f32 {
    (mean / (light + FLOOR * mean)).powi(2).clamp(0.05, 100.0)
}

/// How wrong one light looks beside the right one.
pub(crate) fn part_off(light: f32, right: f32, mean: f32) -> f32 {
    (light - right) / (right + FLOOR * mean)
}

/// A point of a surface whose light is known.
pub(crate) struct Sample {
    pub(crate) read: Read,
    pub(crate) normal: Vec3,
    /// How bright the light of all sources is, and how much the sample counts.
    pub(crate) bright: f32,
    pub(crate) counts: f32,
}

/// Finds the numbers of each place with which the samples read their light: `xyz . normal + w`. They are
/// not the light of the air there, which would come through thin walls.
pub(crate) struct Fit<'a> {
    samples: &'a [Sample],
    sides: Vec<[Vec4; SIDES]>,
    /// How much what the air says counts in each place.
    air: Vec<f32>,
    beside: Vec<(usize, usize, f32)>,
    seams: Vec<(usize, Read, f32)>,
    /// How much holds each place, to go straight to the answer.
    holds: Vec<f32>,
}

impl<'a> Fit<'a> {
    /// `air` has how bright the air is at each place, if it is out of things, and `mean` the usual light.
    pub(crate) fn new(
        cubes: &Cubes,
        samples: &'a [Sample],
        mean: f32,
        air: Option<&[Option<f32>]>,
    ) -> Self {
        let least = DARK * mean;
        let count = cubes.places.len();
        let seen = seen_light(samples, count, least);
        let bright = |place: usize| air.and_then(|it| it[place]).map(|it| it.max(0.0) + least);
        let strength = |place: usize| {
            bright(place).map_or(0.0, |air| {
                let light = seen[place].unwrap_or(air);
                AIR * alike(light, air) * counts(light, mean)
            })
        };
        let axes = [IVec3::X, IVec3::Y, IVec3::Z];
        let pairs: Vec<(usize, usize)> = (0..count)
            .flat_map(|it| axes.iter().filter_map(move |step| Some((it, cubes.beside(it, *step)?))))
            .collect();
        let light = (0..count).map(|it| seen[it].or_else(|| bright(it))).collect();
        let light = filled(light, &pairs, least);
        // Little between a dark side and a bright one, such as those of a wall.
        let pull = |a: f32, b: f32| alike(a, b) * counts(a.max(b), mean);
        let beside = pairs.iter().map(|(a, b)| (*a, *b, BESIDE * pull(light[*a], light[*b])));
        let far = |read: &Read| read.iter().map(|(it, share)| light[it] * share).sum::<f32>();
        let seams = cubes.seams().into_iter();
        let seams = seams.map(|(place, read)| (place, read, pull(light[place], far(&read))));
        let mut fit = Self {
            samples,
            sides: samples.iter().map(|it| sides(it.normal).map(|it| it.extend(1.0))).collect(),
            air: (0..count).map(strength).collect(),
            beside: beside.collect(),
            seams: seams.collect(),
            holds: Vec::new(),
        };
        fit.holds = fit.holds();
        fit
    }

    fn holds(&self) -> Vec<f32> {
        let mut holds: Vec<f32> = self.air.iter().map(|it| it + HOLD).collect();
        for (a, b, strength) in &self.beside {
            holds[*a] += strength;
            holds[*b] += strength;
        }
        let all: f32 = SIDE_COUNTS.iter().sum();
        for sample in self.samples {
            for (place, share) in sample.read.iter() {
                holds[place] += share * share * all * sample.counts;
            }
        }
        for (place, read, strength) in &self.seams {
            holds[*place] += strength;
            for (far, share) in read.iter() {
                holds[far] += strength * share * share;
            }
        }
        holds
    }

    /// The numbers with which each side of each sample reads its `right` light, after so many steps of
    /// conjugate gradients. `air` has those of the light in the air.
    pub(crate) fn solve(
        &self,
        right: impl Fn(usize, usize) -> f32,
        air: Option<&[Vec4]>,
        steps: u32,
    ) -> Vec<Vec4> {
        let air = |place: usize| air.map_or(Vec4::ZERO, |it| it[place]);
        let mut wanted: Vec<Vec4> =
            self.air.iter().enumerate().map(|(place, it)| air(place) * *it).collect();
        for (index, (sample, sides)) in self.samples.iter().zip(&self.sides).enumerate() {
            let one = |side: usize| sides[side] * (right(index, side) * SIDE_COUNTS[side]);
            let sum = (0..SIDES).map(one).sum::<Vec4>() * sample.counts;
            sample.read.iter().for_each(|(place, share)| wanted[place] += sum * share);
        }
        let is_out = |place: usize| self.air[place] > 0.0;
        let mut x: Vec<Vec4> =
            (0..wanted.len()).map(|it| if is_out(it) { air(it) } else { Vec4::ZERO }).collect();
        let mut left: Vec<Vec4> =
            wanted.iter().zip(self.apply(&x)).map(|(wanted, has)| *wanted - has).collect();
        let eased = |left: &[Vec4]| -> Vec<Vec4> {
            left.iter().zip(&self.holds).map(|(it, hold)| *it / *hold).collect()
        };
        let mut way = eased(&left);
        let mut size = dot(&left, &way);
        for _ in 0..steps {
            if size < 1e-12 {
                break;
            }
            let change = self.apply(&way);
            let step = (size / dot(&way, &change)) as f32;
            x.iter_mut().zip(&way).for_each(|(x, way)| *x += *way * step);
            left.iter_mut().zip(&change).for_each(|(left, change)| *left -= *change * step);
            let next = eased(&left);
            let before = std::mem::replace(&mut size, dot(&left, &next));
            let part = (size / before) as f32;
            way.iter_mut().zip(next).for_each(|(way, next)| *way = next + *way * part);
        }
        x
    }

    /// What pulls each place when they have these numbers.
    fn apply(&self, x: &[Vec4]) -> Vec<Vec4> {
        let mut out: Vec<Vec4> =
            x.iter().zip(&self.air).map(|(x, air)| *x * (air + HOLD)).collect();
        for (sample, sides) in self.samples.iter().zip(&self.sides) {
            let read = sample.read.iter().map(|(place, share)| x[place] * share).sum::<Vec4>();
            let one = |(side, counts): (&Vec4, f32)| *side * (side.dot(read) * counts);
            let sum = sides.iter().zip(SIDE_COUNTS).map(one).sum::<Vec4>() * sample.counts;
            sample.read.iter().for_each(|(place, share)| out[place] += sum * share);
        }
        for (a, b, strength) in &self.beside {
            let off = (x[*a] - x[*b]) * *strength;
            out[*a] += off;
            out[*b] -= off;
        }
        for (place, read, strength) in &self.seams {
            let far = read.iter().map(|(it, share)| x[it] * share).sum::<Vec4>();
            let off = (x[*place] - far) * *strength;
            out[*place] += off;
            read.iter().for_each(|(it, share)| out[it] -= off * share);
        }
        out
    }
}

/// The geometric mean of the light that the samples read in each place.
fn seen_light(samples: &[Sample], count: usize, least: f32) -> Vec<Option<f32>> {
    let mut sums = vec![(0.0_f32, 0.0_f32); count];
    for sample in samples {
        for (place, share) in sample.read.iter() {
            sums[place].0 += (sample.bright + least).ln() * share;
            sums[place].1 += share;
        }
    }
    sums.into_iter().map(|(sum, share)| (share > 1e-3).then(|| (sum / share).exp())).collect()
}

/// What nobody knows is as the darkest beside it.
fn filled(mut light: Vec<Option<f32>>, pairs: &[(usize, usize)], least: f32) -> Vec<f32> {
    for _ in 0..FILLS {
        let old = light.clone();
        let both = pairs.iter().flat_map(|(a, b)| [(*a, *b), (*b, *a)]);
        for (place, other) in both.filter(|(place, _)| old[*place].is_none()) {
            if let Some(near) = old[other] {
                light[place] = Some(light[place].map_or(near, |it| it.min(near)));
            }
        }
    }
    light.into_iter().map(|it| it.unwrap_or(least)).collect()
}

/// 1 for the same light, and less the more they differ.
fn alike(a: f32, b: f32) -> f32 {
    (a.min(b) / a.max(b)).powi(2)
}

fn dot(a: &[Vec4], b: &[Vec4]) -> f64 {
    a.iter().zip(b).map(|(a, b)| f64::from(a.dot(*b))).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples on a square of 4 metres at `height`, with a light by their place.
    fn samples(
        cubes: &mut Cubes,
        (height, normal): (f32, Vec3),
        light: impl Fn(Vec3) -> f32,
    ) -> Vec<Sample> {
        let at = |it: u32| it as f32 / 20.0 + 0.02;
        let places = (0..6400).map(|it| Vec3::new(at(it % 80), height, at(it / 80)));
        let places: Vec<Vec3> = places.collect();
        places.iter().for_each(|it| cubes.add(0, *it, normal));
        let one = |place: &Vec3| {
            let (bright, read) = (light(*place), cubes.read(*place, normal).unwrap());
            Sample { read, normal, bright, counts: counts(bright, 1.0) }
        };
        places.iter().map(one).collect()
    }

    fn worst(samples: &[Sample], x: &[Vec4]) -> f32 {
        let off = samples.iter().map(|it| part_off(it.read.light(x, it.normal), it.bright, 1.0));
        off.map(f32::abs).fold(0.0, f32::max)
    }

    #[test]
    fn places_read_a_light_that_changes_little_by_little() {
        let mut cubes = Cubes::new(0.25);
        let all =
            samples(&mut cubes, (0.0, Vec3::Y), |it| 1.0 + it.x * 0.5 + (it.z * 2.0).sin() * 0.3);
        let fit = Fit::new(&cubes, &all, 1.0, None);
        // Each side reads the same, so nothing depends on the direction.
        let x = fit.solve(|sample, _| all[sample].bright, None, 60);
        assert!(worst(&all, &x) < 0.02, "{}", worst(&all, &x));
    }

    #[test]
    fn light_does_not_come_through_a_thin_wall() {
        // Two sides of a roof of 20 centimetres in cells of 25, one 500 times brighter.
        let mut cubes = Cubes::new(0.25);
        samples(&mut cubes, (3.0, Vec3::NEG_Y), |_| 0.0);
        samples(&mut cubes, (3.2, Vec3::Y), |_| 0.0);
        let mut all = samples(&mut cubes, (3.0, Vec3::NEG_Y), |_| 0.01);
        all.extend(samples(&mut cubes, (3.2, Vec3::Y), |_| 5.0));
        // The air says that all of it is bright, as it is above.
        let air = vec![Some(5.0); cubes.places.len()];
        let bright = vec![Vec4::new(0.0, 0.0, 0.0, 5.0); air.len()];
        let fit = Fit::new(&cubes, &all, 1.0, Some(&air));
        let x = fit.solve(|sample, _| all[sample].bright, Some(&bright), 60);
        assert!(worst(&all, &x) < 0.1, "{}", worst(&all, &x));
    }

    #[test]
    fn finer_cubes_say_the_same_as_the_coarser_ones_at_their_edge() {
        let mut cubes = Cubes::new(0.5);
        samples(&mut cubes, (0.0, Vec3::Y), |_| 0.0);
        cubes.add(1, Vec3::new(1.0, 0.0, 1.0), Vec3::Y);
        assert_eq!(cubes.cubes.len(), cubes.levels.iter().map(|it| it.len()).sum::<usize>());
        let all = samples(&mut cubes, (0.0, Vec3::Y), |it| 1.0 + it.x);
        let x = Fit::new(&cubes, &all, 1.0, None).solve(|it, _| all[it].bright, None, 100);
        let seams = cubes.seams();
        assert!(!seams.is_empty());
        for (place, read) in seams {
            let far = read.light(&x, Vec3::Y);
            let near = x[place].dot(Vec3::Y.extend(1.0));
            assert!((near - far).abs() < 0.1, "{near} {far}");
        }
    }
}
