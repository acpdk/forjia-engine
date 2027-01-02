use std::collections::BTreeMap;
use std::f32::consts::TAU;

use forja_assets::in_parallel;
use forja_schema::Camera;
use glam::{Vec3, Vec4};

use crate::chance::Chance;
use crate::fit::{SIDES, sides};
use crate::paths::{Judge, brightness, nudge, ray_of};
use crate::{Source, Zones};

/// The parts of all directions that a guide tells apart, all as large.
const ROWS: usize = 16;
const COLUMNS: usize = 32;
const WAYS: usize = ROWS * COLUMNS;
/// Paths of each surface that find where light comes from, for those near it too.
const SCOUTS: u64 = 48;
/// The part of a way that is given to each of those beside it, because it is seen from other places.
const SPILL: f32 = 0.15;
/// Fewest paths of each surface, and how many are followed before the noise is looked at again.
const FEWEST: u32 = 128;
const TURN: u32 = 64;
/// Paths from each place in the air.
const AIR_PATHS: u32 = 96;
/// The part of the usual light below which noise is not seen.
const DARK: f32 = 0.03;
/// A path may not be so many times brighter than the usual light, or it would leave a spot.
const BRIGHTEST: f32 = 1000.0;

/// A place that is seen, and where its surface looks.
pub(crate) type Seen = (Vec3, Vec3);

/// The light that arrives at a place that is seen.
pub(crate) struct Lit {
    /// For each of its [`sides`], the light of each source.
    pub(crate) sides: Vec<Vec<Vec3>>,
    /// How bright all of them are, with their colours, on each side.
    pub(crate) bright: [f32; SIDES],
    /// How far `bright` may be from the right one on the first side, squared.
    pub(crate) noise: f32,
}

/// What is needed to follow the light of a level.
pub(crate) struct Sight<'a> {
    pub(crate) judge: &'a Judge<'a>,
    pub(crate) sources: &'a [Source],
    pub(crate) colors: &'a [Vec3],
    pub(crate) zones: Zones,
    /// Metres between places that share where their light comes from.
    pub(crate) near: f32,
    pub(crate) paths: u32,
    /// The noise at which a place has enough paths, as a part of its light.
    pub(crate) noise: f32,
    /// How bright the usual light is.
    pub(crate) usual: f32,
}

impl Judge<'_> {
    /// Surfaces that are seen by the cameras, or from where they are, each one in its own turn.
    pub(crate) fn seen(
        &self,
        cameras: &[Camera],
        roam: f32,
        turns: std::ops::Range<u64>,
    ) -> Vec<Seen> {
        let turns: Vec<u64> = turns.collect();
        let seen = in_parallel(&turns, |turn| {
            let mut chance = Chance::new(*turn, 0x5ee);
            let camera = &cameras[*turn as usize % cameras.len()];
            let at = [chance.part(), chance.part()].map(|it| it * 2.0 - 1.0);
            let (start, mut toward) = ray_of(camera, at, WIDEST);
            // Half of them look around, because a player may turn.
            if *turn as usize / cameras.len() % 2 == 1 {
                toward = in_ball(&mut chance).normalize();
            }
            let step = in_ball(&mut chance) * roam;
            // A direction without a length would meet everything.
            let is_free =
                roam > 0.0 && !self.is_near(start, step.normalize(), step.length() + 0.05);
            let start = if is_free { start + step } else { start };
            self.seen_from(start, toward)
        });
        seen.into_iter().flatten().collect()
    }
}

/// Width of the widest screen for each metre of its height.
const WIDEST: f32 = 21.0 / 9.0;

fn in_ball(chance: &mut Chance) -> Vec3 {
    loop {
        let it = Vec3::new(chance.part(), chance.part(), chance.part()) * 2.0 - 1.0;
        if (1e-3..1.0).contains(&it.length_squared()) {
            return it;
        }
    }
}

/// Where the light of a corner of the level comes from: how likely each way or one before it is.
type Guide = Vec<f32>;
type Guides = BTreeMap<([i32; 3], usize), Guide>;

impl Sight<'_> {
    /// How bright the light of all sources is with their colours.
    pub(crate) fn bright(&self, light: &[Vec3]) -> f32 {
        light.iter().zip(self.colors).map(|(light, color)| brightness(*light * *color)).sum()
    }

    /// The light that arrives along a ray, and how bright it is, which never leaves a spot.
    pub(crate) fn follow(&self, ray: (Vec3, Vec3), chance: &mut Chance) -> (Vec<Vec3>, f32) {
        let mut found = vec![Vec3::ZERO; self.sources.len()];
        self.judge.add_light(ray, (self.sources, Some(&self.zones)), chance, &mut found);
        let bright = self.bright(&found);
        let most = self.usual * BRIGHTEST;
        if bright <= most {
            return (found, bright);
        }
        found.iter_mut().for_each(|it| *it *= most / bright);
        (found, most)
    }

    /// The light that arrives at each place.
    pub(crate) fn light_of(&self, seen: &[Seen]) -> Vec<Lit> {
        let guides = self.guides(seen);
        in_parallel(seen, |place| self.lit(*place, &guides[&self.corner(*place)]))
    }

    fn corner(&self, (place, normal): Seen) -> ([i32; 3], usize) {
        let axis = normal.abs().max_position();
        let cube = (place / self.near).floor().as_ivec3().to_array();
        (cube, axis * 2 + usize::from(normal[axis] < 0.0))
    }

    /// Where the light of each corner of the level comes from. Most paths go there: a dark room that is lit
    /// through a door would need thousands of blind ones.
    fn guides(&self, seen: &[Seen]) -> Guides {
        let scouts = in_parallel(seen, |(place, normal)| {
            let one = |turn| {
                let mut chance = Chance::new(seed_of(*place) ^ 0x9d1d, turn);
                let toward = chance.around(*normal);
                let start = *place + *normal * nudge(*place);
                (way_of(toward), self.follow((start, toward), &mut chance).1)
            };
            (0..SCOUTS).map(one).collect::<Vec<_>>()
        });
        let mut guides = Guides::new();
        for (seen, ways) in seen.iter().zip(scouts) {
            let guide = guides.entry(self.corner(*seen)).or_insert_with(|| vec![0.0; WAYS]);
            ways.into_iter().for_each(|(way, light)| guide[way] += light);
        }
        guides.values_mut().for_each(|it| *it = likely_ways(it));
        guides
    }

    /// The light in the air at a place, as numbers that a [`crate::fit::Fit`] finds for each source and
    /// colour, and how bright it is. Nothing inside a thing.
    pub(crate) fn air(&self, place: Vec3) -> Option<(Vec<[Vec4; 3]>, f32)> {
        let mut sums = vec![[Vec4::ZERO; 3]; self.sources.len()];
        let (mut backs, mut sum) = (0, 0.0);
        for turn in 0..AIR_PATHS {
            let mut chance = Chance::new(seed_of(place), u64::from(turn));
            let toward = in_ball(&mut chance).normalize();
            backs += u32::from(self.judge.sees_a_back(place, toward));
            let (found, bright) = self.follow((place, toward), &mut chance);
            sum += bright;
            for (sums, light) in sums.iter_mut().zip(found) {
                let looks = (toward * 2.0).extend(1.0) / AIR_PATHS as f32;
                sums.iter_mut()
                    .zip(light.to_array())
                    .for_each(|(sum, light)| *sum += looks * light);
            }
        }
        (backs * 5 < AIR_PATHS).then(|| (sums, sum / AIR_PATHS as f32))
    }

    fn lit(&self, (place, normal): Seen, guide: &Guide) -> Lit {
        let start = place + normal * nudge(place);
        let looks = sides(normal);
        let mut sums = vec![vec![Vec3::ZERO; self.sources.len()]; SIDES];
        let (mut sum, mut squares, mut count) = (0.0_f32, 0.0_f32, 0.0_f32);
        for turn in 0..self.paths {
            if turn >= FEWEST && turn % TURN == 0 {
                // Calm places take few paths.
                let mean = sum / count;
                let noise = ((squares / count - mean * mean).max(0.0) / count).sqrt();
                if noise < self.noise * (mean + DARK * self.usual) {
                    break;
                }
            }
            count += 1.0;
            let mut chance = Chance::new(seed_of(place), u64::from(turn));
            let (toward, likely) = choose(normal, guide, turn, &mut chance);
            if normal.dot(toward) <= 0.0 {
                continue;
            }
            let (found, bright) = self.follow((start, toward), &mut chance);
            let one = bright * normal.dot(toward) / likely;
            sum += one;
            squares += one * one;
            for (side, sums) in looks.iter().zip(&mut sums) {
                let share = side.dot(toward).max(0.0) / likely;
                sums.iter_mut().zip(&found).for_each(|(sum, light)| *sum += *light * share);
            }
        }
        sums.iter_mut().flatten().for_each(|it| *it /= count);
        let bright = std::array::from_fn(|side| self.bright(&sums[side]));
        let mean = sum / count;
        Lit { sides: sums, bright, noise: (squares / count - mean * mean).max(0.0) / count }
    }
}

/// A direction from which light may come to a surface, and how likely it was, times pi: half of them as
/// the guide says, and the rest as light counts, or all alike.
fn choose(normal: Vec3, guide: &Guide, turn: u32, chance: &mut Chance) -> (Vec3, f32) {
    let toward = match turn % 4 {
        0 => chance.around(normal),
        2 => in_ball(chance).normalize(),
        _ => {
            let part = chance.part();
            let way = guide.partition_point(|it| *it < part).min(WAYS - 1);
            let row = (way / COLUMNS) as f32 + chance.part();
            let column = (way % COLUMNS) as f32 + chance.part();
            let height = 1.0 - row * 2.0 / ROWS as f32;
            let angle = column * TAU / COLUMNS as f32;
            let radius = (1.0 - height * height).max(0.0).sqrt();
            Vec3::new(radius * angle.cos(), height, radius * angle.sin())
        }
    };
    let toward = if turn % 4 == 2 && normal.dot(toward) < 0.0 { -toward } else { toward };
    let way = way_of(toward);
    let before = if way == 0 { 0.0 } else { guide[way - 1] };
    let guided = (guide[way] - before) * WAYS as f32 / 4.0;
    (toward, 0.25 * normal.dot(toward).max(0.0) + 0.125 + 0.5 * guided)
}

fn way_of(toward: Vec3) -> usize {
    let row = ((1.0 - toward.y) * 0.5 * ROWS as f32) as usize;
    let column = toward.z.atan2(toward.x).rem_euclid(TAU) / TAU * COLUMNS as f32;
    row.min(ROWS - 1) * COLUMNS + (column as usize).min(COLUMNS - 1)
}

fn likely_ways(found: &[f32]) -> Guide {
    let mut spread = found.to_vec();
    for (way, light) in found.iter().enumerate() {
        let (row, column) = (way / COLUMNS, way % COLUMNS);
        let beside = [
            (row, (column + 1) % COLUMNS),
            (row, (column + COLUMNS - 1) % COLUMNS),
            (row.saturating_sub(1), column),
            ((row + 1).min(ROWS - 1), column),
        ];
        beside.iter().for_each(|(row, column)| spread[row * COLUMNS + column] += light * SPILL);
    }
    let all = spread.iter().sum::<f32>().max(1e-9);
    let mut sum = 0.0;
    for it in &mut spread {
        sum += *it / all;
        *it = sum;
    }
    spread
}

fn seed_of(place: Vec3) -> u64 {
    let [x, y, z] = place.to_array().map(|it| u64::from(it.to_bits()));
    x << 32 ^ y << 11 ^ z
}
