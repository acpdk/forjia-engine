use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use forja_assets::in_parallel;
use forja_render::{
    Frame, Item, MOST_LEVELS, PreparedKind, PreparedLight, PreparedSource, PreparedThing,
    pack_light,
};
use forja_schema::Camera;
use glam::{Vec3, Vec4};

use crate::cubes::Cubes;
use crate::fit::{Fit, Sample, counts, part_off};
use crate::paths::{Judge, nudge};
use crate::sight::{Lit, Seen, Sight};
use crate::{Source, Zones};

/// Surfaces that are looked at first, and how many times more to find those of the small cells.
const LOOKS: u64 = 60_000;
const MORE_LOOKS: u64 = 16;
/// Samples that each small cell of a surface wants.
const ENOUGH: usize = 4;
/// Paths of light from each sample, unless its noise is less than this part of its light before.
const PATHS: u32 = 512;
const NOISE: f32 = 0.04;
/// Most cubes, and how wrong a cube may be, as a part of its light, before finer ones take its place.
const MOST_CUBES: usize = 2500;
const WRONG: f32 = 0.035;
const FEWEST_SAMPLES: usize = 4;
/// Steps of a fit that only says where it is wrong, and of the last one.
const ROUGH_STEPS: u32 = 25;
const STEPS: u32 = 60;
/// Metres of what has nothing under it.
const NO_GROUND: f32 = 1000.0;
/// The part of the light of a place, and of the usual light, that a source must give to be kept there.
const SEEN: f32 = 0.01;
const SEEN_OF_USUAL: f32 = 0.0005;
/// The mean noise that makes a sample count half.
const HALF_NOISE: f32 = 0.02;

/// Everything that was looked at, and its light with each place of what opens, first the usual ones.
struct Known {
    seen: Vec<Seen>,
    lit: Vec<Vec<Lit>>,
    /// The mean light with each of those places.
    means: Vec<f32>,
}

impl Judge<'_> {
    /// Computes the light that arrives from all sides at all that these cameras may see, apart for each
    /// source, with the sun in each of these directions. It takes from half a minute to a few, and as long
    /// again for each of `poses`: another place of a thing, and the judge of the frame that has it there.
    pub fn prepare(
        &self,
        cameras: &[Camera],
        suns: &[[f32; 3]],
        poses: &[(PreparedThing, Judge<'_>)],
    ) -> PreparedLight {
        let sources = Source::all(self.frame, suns);
        let colors: Vec<Vec3> = sources.iter().map(|it| usual_color(self, *it)).collect();
        let first = self.seen(cameras, 0.0, 0..LOOKS / 8);
        let coarsest = coarsest(cameras, &first);
        let judges: Vec<&Judge<'_>> =
            [self].into_iter().chain(poses.iter().map(|it| &it.1)).collect();
        let look = |turns: Range<u64>| {
            let mut seen = self.seen(cameras, coarsest, turns.clone());
            // What each place of a door lets see, such as the room behind it.
            for judge in &judges[1..] {
                let known: BTreeSet<_> =
                    seen.iter().map(|it| corner_of(*it, coarsest / 8.0)).collect();
                let other = judge.seen(cameras, coarsest, turns.clone());
                seen.extend(
                    other.into_iter().filter(|it| !known.contains(&corner_of(*it, coarsest / 8.0))),
                );
            }
            seen
        };
        let seen = look(0..LOOKS);
        let eyes = apart(cameras, coarsest);
        let mut sights: Vec<Sight<'_>> = Vec::new();
        for judge in judges.iter().copied() {
            let mut sight = Sight {
                judge,
                sources: &sources,
                colors: &colors,
                zones: Zones::new(judge, &sources, (&eyes, &seen), coarsest / 4.0),
                near: coarsest,
                paths: PATHS,
                noise: NOISE,
                usual: f32::INFINITY,
            };
            sight.usual = sight.usual_light(&seen);
            sights.push(sight);
        }
        let lit: Vec<Vec<Lit>> = sights.iter().map(|it| it.light_outside(&seen)).collect();
        let mean = |lit: &Vec<Lit>| {
            lit.iter().map(|it| it.bright[0]).sum::<f32>() / lit.len().max(1) as f32
        };
        let means = lit.iter().map(mean).collect();
        let mut known = Known { seen, lit, means };
        let mut cubes = known.cubes(coarsest, &eyes);
        known.fill(&mut cubes, &sights, look(LOOKS..LOOKS * MORE_LOOKS));
        let light = known.fitted(&cubes, &sights[0], 0);
        let whole = whole_light(&light, &colors);
        let mut kept = self.kept(&sources, (&colors, &whole), &light, 0);
        for (pose, sight) in sights.iter().enumerate().skip(1) {
            let mut other = known.fitted(&cubes, sight, pose);
            let changed = whole_light(&other, &colors);
            let most: Vec<f32> = whole.iter().zip(changed).map(|(a, b)| a.max(b)).collect();
            // Only what it changes.
            let pairs = other.iter_mut().zip(&light).flat_map(|(a, b)| a.iter_mut().zip(b));
            pairs.for_each(|(a, b)| a.iter_mut().zip(b).for_each(|(a, b)| *a -= *b));
            kept.extend(self.kept(&sources, (&colors, &most), &other, pose as u32));
        }
        PreparedLight {
            coarsest,
            levels: cubes
                .levels
                .iter()
                .map(|it| it.iter().map(|(a, b)| (*a, *b as u32)).collect())
                .collect(),
            places: cubes.places.len() as u32,
            below: (0..cubes.places.len()).map(|it| self.far_below(cubes.place(it))).collect(),
            sunny: self.sunny(&cubes, suns),
            sources: kept,
            things: Self::things(self.frame),
            poses: poses.iter().map(|it| it.0).collect(),
            cubes: cubes.cubes,
        }
    }

    /// Whether the sun arrives at each place, with a bit for each of its directions.
    fn sunny(&self, cubes: &Cubes, suns: &[[f32; 3]]) -> Vec<u32> {
        let suns: Vec<Vec3> = suns.iter().map(|it| Vec3::from(*it).normalize_or(Vec3::Y)).collect();
        let places: Vec<Vec3> = (0..cubes.places.len()).map(|it| cubes.place(it)).collect();
        in_parallel(&places, |place| {
            let is_lit =
                |sun: Vec3| !self.is_near(*place + sun * nudge(*place), sun, f32::INFINITY);
            let bits = (0..32).zip(&suns).map(|(index, sun)| u32::from(is_lit(*sun)) << index);
            bits.sum()
        })
    }

    /// Metres from a place down to what is under it. What is inside of a thing, as the ground, is on it.
    fn far_below(&self, place: Vec3) -> f32 {
        if [Vec3::Y, Vec3::NEG_Y].iter().any(|toward| self.sees_a_back(place, *toward)) {
            return 0.0;
        }
        self.seen_from(place, Vec3::NEG_Y).map_or(NO_GROUND, |it| place.distance(it.0))
    }

    /// The things of a frame that the prepared light counts with.
    pub fn things(frame: &Frame) -> Vec<PreparedThing> {
        let groups = frame.groups.iter().map(|it| &it.model);
        let models = frame.models.iter().chain(groups).map(|it| it.item);
        let coats = frame.coats.iter().map(|it| it.item);
        let all = frame.items.iter().copied().chain(models).chain(coats);
        let one = |it: Item| PreparedThing {
            id: it.id,
            position: it.position,
            rotation: it.rotation,
            size: it.size,
        };
        all.map(one).collect()
    }

    /// The light of each source only where it is seen, beside the `whole` one of all.
    fn kept(
        &self,
        sources: &[Source],
        (colors, whole): (&[Vec3], &[f32]),
        light: &[Vec<[Vec4; 3]>],
        pose: u32,
    ) -> Vec<PreparedSource> {
        let count = whole.len();
        let usual = whole.iter().sum::<f32>() / count.max(1) as f32;
        let one = |((source, color), light): ((&Source, &Vec3), &Vec<[Vec4; 3]>)| {
            let is_seen = |place: &usize| {
                bright(&light[*place], *color) > SEEN * whole[*place] + SEEN_OF_USUAL * usual
            };
            let places: Vec<usize> = (0..count).filter(is_seen).collect();
            let kind = match source {
                Source::SkyTop => PreparedKind::SkyTop,
                Source::SkyHorizon => PreparedKind::SkyHorizon,
                Source::SkyGround => PreparedKind::SkyGround,
                Source::Glow => PreparedKind::Glow,
                Source::Sun(toward) => PreparedKind::Sun(*toward),
                Source::Lamp(index) => {
                    let item = &self.frame.lamps[*index].item;
                    PreparedKind::Lamp(item.id, item.position)
                }
            };
            PreparedSource {
                kind,
                pose,
                light: places.iter().map(|it| pack_light(&light[*it])).collect(),
                places: places.into_iter().map(|it| it as u32).collect(),
            }
        };
        sources.iter().zip(colors).zip(light).map(one).collect()
    }
}

/// How bright a light is with its colour.
fn bright(light: &[Vec4; 3], color: Vec3) -> f32 {
    let one = |(it, color): (&Vec4, f32)| (it.w.abs() + it.truncate().length()) * color;
    light.iter().zip(color.to_array()).map(one).sum()
}

/// How bright the light of all the sources is in each place.
fn whole_light(light: &[Vec<[Vec4; 3]>], colors: &[Vec3]) -> Vec<f32> {
    let of =
        |place: usize| light.iter().zip(colors).map(|(it, color)| bright(&it[place], *color)).sum();
    (0..light.first().map_or(0, Vec::len)).map(of).collect()
}

/// The colour with which a source is weighed: one that is off now may be on later.
fn usual_color(judge: &Judge<'_>, source: Source) -> Vec3 {
    source.color(judge.frame).max(Vec3::splat(0.05))
}

/// Metres of the largest cells, as a power of 2: larger where what is seen is far.
fn coarsest(cameras: &[Camera], seen: &[Seen]) -> f32 {
    let eyes: Vec<Vec3> = cameras.iter().map(|it| it.position.into()).collect();
    let near = |it: &Seen| eyes.iter().map(|eye| eye.distance(it.0)).fold(f32::INFINITY, f32::min);
    let mut far: Vec<f32> = seen.iter().map(near).collect();
    far.sort_by(f32::total_cmp);
    let far = far.get(far.len() * 9 / 10).copied().unwrap_or(1.0);
    (far / 9.0).log2().round().clamp(-3.0, 4.0).exp2()
}

/// Where the cameras are, without those that are near another.
fn apart(cameras: &[Camera], near: f32) -> Vec<Vec3> {
    let mut eyes: Vec<Vec3> = Vec::new();
    for eye in cameras.iter().map(|it| Vec3::from(it.position)) {
        if eyes.iter().all(|it| it.distance(eye) > near) {
            eyes.push(eye);
        }
    }
    eyes
}

/// The small cube of a place, and the axis that it looks along.
fn corner_of((place, normal): Seen, side: f32) -> ([i32; 3], usize) {
    ((place / side).floor().as_ivec3().to_array(), normal.abs().max_position())
}

impl Sight<'_> {
    /// The light of each place. One that is now inside of something that opens says nothing.
    fn light_outside(&self, seen: &[Seen]) -> Vec<Lit> {
        let mut lit = self.light_of(seen);
        let is_inside = in_parallel(seen, |(place, normal)| {
            self.judge.sees_a_back(*place + *normal * 1e-3, *normal)
        });
        for (lit, _) in lit.iter_mut().zip(is_inside).filter(|it| it.1) {
            lit.noise = f32::INFINITY;
        }
        lit
    }

    /// How bright the middle one of some places is.
    fn usual_light(&self, seen: &[Seen]) -> f32 {
        let some: Vec<Seen> =
            seen.iter().step_by(seen.len().div_ceil(2000).max(1)).copied().collect();
        let mut found: Vec<f32> = self.light_of(&some).iter().map(|it| it.bright[0]).collect();
        found.sort_by(f32::total_cmp);
        found.get(found.len() / 2).copied().unwrap_or(0.0).max(1e-6)
    }
}

impl Known {
    fn samples(&self, cubes: &Cubes, pose: usize) -> Vec<Sample> {
        let mean = self.means[pose];
        let one = |((place, normal), lit): (&Seen, &Lit)| {
            let bright = lit.bright[0];
            // What is full of noise says little.
            let noise = lit.noise / (HALF_NOISE * (bright + 0.05 * mean)).powi(2);
            Some(Sample {
                read: cubes.read(*place, *normal)?,
                normal: *normal,
                bright,
                counts: counts(bright, mean) / (1.0 + noise),
            })
        };
        self.seen.iter().zip(&self.lit[pose]).filter_map(one).collect()
    }

    /// Cubes where there are surfaces, and finer ones only where those are wrong.
    fn cubes(&self, coarsest: f32, eyes: &[Vec3]) -> Cubes {
        let mut cubes = Cubes::new(coarsest);
        for (place, normal) in &self.seen {
            cubes.add(0, *place, *normal);
            // What will be in the air until there has its light too.
            let near = |a: &&Vec3, b: &&Vec3| a.distance(*place).total_cmp(&b.distance(*place));
            let Some(eye) = eyes.iter().min_by(near) else { continue };
            let steps = (eye.distance(*place) / coarsest / 2.0).ceil();
            for step in 0..steps as u32 {
                cubes.add(0, eye.lerp(*place, step as f32 / steps), Vec3::ZERO);
            }
        }
        for _ in 1..MOST_LEVELS {
            // How wrong each cube is with the places of what opens that leave it worst.
            let mut wrong: BTreeMap<(usize, usize), (f32, usize)> = BTreeMap::new();
            for (pose, (known, mean)) in self.lit.iter().zip(&self.means).enumerate() {
                let samples = self.samples(&cubes, pose);
                let fit = Fit::new(&cubes, &samples, *mean, None);
                let x = fit.solve(|sample, side| known[sample].bright[side], None, ROUGH_STEPS);
                let mut now: BTreeMap<(usize, usize), (f32, usize)> = BTreeMap::new();
                for (sample, lit) in samples.iter().zip(known).filter(|it| it.0.counts > 0.0) {
                    let off = part_off(sample.read.light(&x, sample.normal), sample.bright, *mean);
                    // Finer cubes do not take away the noise.
                    let noise = lit.noise / (sample.bright + 0.05 * mean).powi(2);
                    let sum = now.entry((sample.read.level, sample.read.cube)).or_default();
                    sum.0 += off.abs().min(4.0).powi(2) - noise;
                    sum.1 += 1;
                }
                for (cube, sum) in now {
                    let most = wrong.entry(cube).or_insert(sum);
                    if sum.0 > most.0 {
                        *most = sum;
                    }
                }
            }
            let mut order: Vec<_> = wrong.into_iter().collect();
            order.sort_by(|a, b| b.1.0.total_cmp(&a.1.0).then(a.0.cmp(&b.0)));
            let room = MOST_CUBES.saturating_sub(cubes.cubes.len()) / 5;
            let split: BTreeSet<usize> = order
                .into_iter()
                .take(room)
                .filter(|((level, _), (off, count))| {
                    let is_wrong = off / *count as f32 > WRONG * WRONG;
                    *count >= FEWEST_SAMPLES && is_wrong && level + 1 < MOST_LEVELS
                })
                .map(|((_, cube), _)| cube)
                .collect();
            if split.is_empty() {
                break;
            }
            let read: Vec<_> = self.seen.iter().map(|it| cubes.read(it.0, it.1)).collect();
            for (read, (place, normal)) in read.iter().zip(&self.seen) {
                if let Some(read) = read
                    && split.contains(&read.cube)
                    && cubes.cubes.len() < MOST_CUBES
                {
                    cubes.add(read.level + 1, *place, *normal);
                }
            }
        }
        cubes
    }

    /// Looks at more places in the cells that have few, which would say anything. What nothing saw before
    /// gets its cube.
    fn fill(&mut self, cubes: &mut Cubes, sights: &[Sight<'_>], more: Vec<Seen>) {
        let mut cells: BTreeMap<(u32, u32, usize), usize> = BTreeMap::new();
        let mut is_wanted = |(place, normal): &Seen| {
            let Some(read) = cubes.read(*place, *normal) else {
                cubes.add(0, *place, *normal);
                return true;
            };
            let side = normal.abs().max_position();
            let count = cells.entry((read.places[0], read.places[7], side)).or_default();
            *count += 1;
            *count <= ENOUGH
        };
        self.seen.iter().for_each(|it| {
            is_wanted(it);
        });
        let more: Vec<Seen> = more.into_iter().filter(|it| is_wanted(it)).collect();
        for (lit, sight) in self.lit.iter_mut().zip(sights) {
            lit.extend(sight.light_outside(&more));
        }
        self.seen.extend(more);
    }

    /// The numbers of each source and colour in each place.
    fn fitted(&self, cubes: &Cubes, sight: &Sight<'_>, pose: usize) -> Vec<Vec<[Vec4; 3]>> {
        let places: Vec<Vec3> = (0..cubes.places.len()).map(|it| cubes.place(it)).collect();
        let air = in_parallel(&places, |it| sight.air(*it));
        let bright: Vec<Option<f32>> = air.iter().map(|it| it.as_ref().map(|it| it.1)).collect();
        let samples = self.samples(cubes, pose);
        let fit = Fit::new(cubes, &samples, self.means[pose], Some(&bright));
        let jobs: Vec<(usize, usize)> =
            (0..sight.sources.len()).flat_map(|source| [0, 1, 2].map(|it| (source, it))).collect();
        let found = in_parallel(&jobs, |(source, color)| {
            let air: Vec<Vec4> = air
                .iter()
                .map(|it| it.as_ref().map_or(Vec4::ZERO, |it| it.0[*source][*color]))
                .collect();
            let right =
                |sample: usize, side: usize| self.lit[pose][sample].sides[side][*source][*color];
            fit.solve(right, Some(&air), STEPS)
        });
        let sources = found.as_chunks::<3>().0;
        let joined = |[red, green, blue]: &[Vec<Vec4>; 3]| {
            red.iter().zip(green).zip(blue).map(|((r, g), b)| [*r, *g, *b]).collect()
        };
        sources.iter().map(joined).collect()
    }
}
