use std::collections::BTreeMap;

use forja_assets::in_parallel;
use glam::Vec3;

use crate::Source;
use crate::chance::Chance;
use crate::paths::{Hit, Judge, nudge};

/// Metres of a zone for each metre to the nearest eye: what is far is seen smaller.
const SIDE_PER_METRE: f32 = 1.0 / 24.0;
/// Paths from each surface that was given, and bounces of each one, that find where light goes through.
const SCOUTS: u64 = 4;
const SCOUT_BOUNCES: u32 = 4;
/// Most places that a zone keeps to start its paths from.
const PLACES: usize = 32;
/// Paths from each zone, fewer when there are many of them, which join their noise.
const FEWEST_PATHS: usize = 128;
const MOST_PATHS: usize = 1024;
const ALL_PATHS: usize = 12_000_000;
/// Light goes from zone to zone until a bounce adds less than this share, or so many times.
const LEAST: f32 = 1e-4;
const MOST_ROUNDS: u32 = 500;

/// The light of each source that arrives from all sides at the surfaces of a level, zone by zone, so
/// that a path of light may end at the first thing that it meets: thousands of times less noise in a room
/// where light only gets in through a door.
pub struct Zones {
    eyes: Vec<Vec3>,
    finest: f32,
    known: BTreeMap<Zone, usize>,
    /// For each zone, the light of each source.
    light: Vec<Vec<Vec3>>,
}

/// How many times the side doubled, the cube, and the side of it that the surface looks at.
type Zone = (u32, [i32; 3], usize);

/// The share of what arrives at each zone that goes on to another.
type Links = BTreeMap<usize, Vec3>;

/// A place of a surface, and where it looks.
type Place = (Vec3, Vec3);

impl Zones {
    /// Of all the surfaces that light goes through on its way to those in `seen`. The smallest zones have
    /// `finest` metres of a side, near one of the `eyes`.
    pub fn new(
        judge: &Judge<'_>,
        sources: &[Source],
        (eyes, seen): (&[Vec3], &[Place]),
        finest: f32,
    ) -> Self {
        let mut zones =
            Self { eyes: eyes.to_vec(), finest, known: BTreeMap::new(), light: Vec::new() };
        let seeds: Vec<(u64, Place)> = (0..).zip(seen.iter().copied()).collect();
        let mut places: Vec<Vec<Place>> = Vec::new();
        for place in in_parallel(&seeds, |it| judge.scout(*it)).into_iter().flatten() {
            let zone = zones.zone(zones.size(place.0), place);
            let index = *zones.known.entry(zone).or_insert(places.len());
            if index == places.len() {
                places.push(Vec::new());
            }
            if places[index].len() < PLACES {
                places[index].push(place);
            }
        }
        let paths = (ALL_PATHS / places.len().max(1)).clamp(FEWEST_PATHS, MOST_PATHS) as u32;
        let places: Vec<(u64, Vec<Place>)> = (0..).zip(places).collect();
        let (straight, links): (Vec<_>, Vec<_>) =
            in_parallel(&places, |it| zones.links(judge, sources, it, paths)).into_iter().unzip();
        zones.light = bounce(straight, &links);
        zones
    }

    /// What arrives at a zone without going through another, and the share that comes from each other.
    fn links(
        &self,
        judge: &Judge<'_>,
        sources: &[Source],
        (seed, places): &(u64, Vec<Place>),
        paths: u32,
    ) -> (Vec<Vec3>, Links) {
        let mut sum = vec![Vec3::ZERO; sources.len()];
        let mut links = Links::new();
        for path in 0..paths {
            let mut chance = Chance::new(*seed, u64::from(path));
            let (place, normal) = places[path as usize % places.len()];
            let ray = (place + normal * nudge(place), chance.around(normal));
            let end = judge.follow_each(ray, sources, Some(self), &mut chance, &mut sum);
            if let Some((zone, share)) = end {
                *links.entry(zone).or_default() += share / paths as f32;
            }
        }
        sum.iter_mut().for_each(|it| *it /= paths as f32);
        (sum, links)
    }

    /// Adds a share of what arrives at a zone.
    pub(crate) fn add_to(&self, found: &mut [Vec3], zone: usize, share: Vec3) {
        found.iter_mut().zip(&self.light[zone]).for_each(|(sum, light)| *sum += share * *light);
    }

    /// The zone where a path of light met something, after `far` metres. None where it is not known, or
    /// so near that the zone would be seen.
    pub(crate) fn at(&self, hit: &Hit, far: f32, chance: &mut Chance) -> Option<usize> {
        let size = self.size(hit.place);
        let side = self.side(size);
        if far < side * 1.5 {
            return None;
        }
        // Another place near, so that the edges between zones are not seen.
        let (across, up) = hit.flat.any_orthonormal_pair();
        let step = (across * (chance.part() - 0.5) + up * (chance.part() - 0.5)) * side;
        let known = |place| self.known.get(&self.zone(size, (place, hit.flat)));
        known(hit.place + step).or_else(|| known(hit.place)).copied()
    }

    /// How many times the side of a zone there is doubled.
    fn size(&self, place: Vec3) -> u32 {
        let away = self.eyes.iter().map(|eye| eye.distance_squared(place));
        let away = away.fold(f32::INFINITY, f32::min).sqrt();
        (away * SIDE_PER_METRE / self.finest).clamp(1.0, 1e6).log2() as u32
    }

    fn side(&self, size: u32) -> f32 {
        self.finest * 2.0_f32.powi(size as i32)
    }

    fn zone(&self, size: u32, (place, normal): Place) -> Zone {
        let axis = normal.abs().max_position();
        // Not on the edge between two cubes, where most floors and walls are.
        let cube = place / self.side(size) + normal * 0.01;
        let cube = cube.to_array().map(|it| it.floor() as i32);
        (size, cube, axis * 2 + usize::from(normal[axis] < 0.0))
    }
}

/// All the light, from what arrives at first and how it goes from zone to zone.
fn bounce(straight: Vec<Vec<Vec3>>, links: &[Links]) -> Vec<Vec<Vec3>> {
    let mut all = straight.clone();
    let mut last = straight;
    let size = |light: &[Vec<Vec3>]| light.iter().flatten().map(|it| it.element_sum()).sum::<f32>();
    for _ in 0..MOST_ROUNDS {
        last = in_parallel(links, |links| {
            let mut sum = vec![Vec3::ZERO; last.first().map_or(0, Vec::len)];
            for (zone, share) in links {
                sum.iter_mut().zip(&last[*zone]).for_each(|(sum, light)| *sum += *share * *light);
            }
            sum
        });
        for (all, last) in all.iter_mut().flatten().zip(last.iter().flatten()) {
            *all += *last;
        }
        if size(&last) <= LEAST * size(&all) {
            break;
        }
    }
    all
}

impl Judge<'_> {
    /// A place, and those where paths of light that arrive at it bounced before.
    fn scout(&self, (seed, seen): (u64, Place)) -> Vec<Place> {
        let mut found = vec![seen];
        for path in 0..SCOUTS {
            let mut chance = Chance::new(seed, path);
            let (mut place, mut normal) = seen;
            for _ in 0..SCOUT_BOUNCES {
                let start = place + normal * nudge(place);
                let toward = chance.around(normal);
                let drawn = |opacity: f32| opacity >= 1.0 || chance.part() < opacity;
                let Some(hit) = self.hit(start, toward, false, drawn) else { break };
                (place, normal) = (hit.place, hit.flat);
                found.push((place, normal));
            }
        }
        found
    }
}
