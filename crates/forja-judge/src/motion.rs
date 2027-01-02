use std::collections::{BTreeMap, BTreeSet};

use forja_assets::in_parallel;
use forja_render::{Art, Frame, Image, Item};
use forja_schema::{Camera, NEAR_METRES, Projection};
use glam::{Quat, Vec2, Vec3};

use crate::Judge;
use crate::paths::{nudge, ray_of};

/// Pixels of a side of each zone.
const ZONE: usize = 8;
/// Levels of a zone that begin to be seen, as the root of the mean square of its pixels. What jumps once is
/// seen less than what flickers all the time.
const FLICKER: f32 = 1.0;
const JUMP: f32 = 2.5;
const TRAIL: f32 = 4.0;
/// How many times what flickers a jump has to be.
const APART: f32 = 3.0;
/// The oldest picture whose colours are looked for in a trail.
const OLDEST: usize = 6;
/// Pictures before and after one in which the right picture may do the same change: a fast picture that is
/// smooth, but a little late, does not jump.
const BEFORE: usize = 4;
const AFTER: usize = 2;
/// Levels that a place has to change in the right picture for a trail to be told there.
const CHANGED: f32 = 4.0;
/// The part of the mistake that the picture of before has to explain.
const EXPLAINED: f32 = 0.5;
/// A trail is seen in at least so many pictures.
const LASTING: usize = 3;
/// How far the background is, in metres, to know where it was.
const BACKGROUND: f32 = 1e5;

/// How a fast picture fails when things move.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FaultKind {
    /// It changes all the time more than it should.
    Flicker,
    /// It changes at once, in some pictures, more than it should.
    Jump,
    /// It still shows what was there before.
    Trail,
}

impl FaultKind {
    /// Levels from which it is a fault.
    fn least(self) -> f32 {
        match self {
            Self::Flicker => FLICKER,
            Self::Jump => JUMP,
            Self::Trail => TRAIL,
        }
    }

    /// The levels of a zone, from those of all the pictures, the lowest first.
    fn of(self, values: &[f32]) -> f32 {
        let usual = values.get(values.len() / 2).copied().unwrap_or_default();
        let most = values.last().copied().unwrap_or_default();
        match self {
            Self::Flicker => usual,
            Self::Jump if most > APART * usual => most,
            Self::Jump => 0.0,
            Self::Trail => values.iter().rev().nth(LASTING - 1).copied().unwrap_or_default(),
        }
    }
}

/// Zones side by side that fail in the same way on the same thing.
#[derive(Clone, Debug)]
pub struct Fault {
    /// How it fails.
    pub kind: FaultKind,
    /// The `id` of the thing on which it is seen. Nothing in the background.
    pub thing: Option<u64>,
    /// The `id` of a thing that moves and passed by there, or whose shadow did.
    pub mover: Option<u64>,
    /// Levels of a screen, from 0 to 255, in its worst zone: what it changes too much, or what is left of
    /// before.
    pub levels: f32,
    /// How many zones it has.
    pub zones: usize,
    /// Left, top, right and bottom in pixels, without the last ones.
    pub pixels: [u32; 4],
    /// Where the surface of its worst zone is, in metres.
    pub place: Option<Vec3>,
    /// The pictures in which it is worst, in order. All of them count from 0.
    pub pictures: Vec<usize>,
}

/// What is wrong in pictures that follow each other.
#[derive(Clone, Debug)]
pub struct Motion {
    /// The worst first.
    pub faults: Vec<Fault>,
    /// The root of the mean square of what each kind has in all zones, also where it is too little to be a
    /// fault: the numbers to make smaller.
    pub levels: BTreeMap<FaultKind, f32>,
}

/// One of the pictures.
pub struct Moment {
    /// As it was seen, after those before.
    fast: Picture,
    /// As it has to be.
    right: Picture,
    camera: Camera,
    items: BTreeMap<u64, Item>,
    /// The `id` and the place of what is in the middle of each pixel.
    points: Vec<Option<(u64, Vec3)>>,
    /// In each zone, what is seen and what is in the way of the light.
    near: Vec<BTreeSet<u64>>,
}

/// Levels from 0 to 255.
struct Picture {
    size: (usize, usize),
    levels: Vec<Vec3>,
}

/// Where each pixel was in another picture, in pixels.
type Way = Vec<Vec2>;

impl Moment {
    /// `fast` is the picture of `frame` as a player sees it, drawn after those before, and `right` the same
    /// drawn alone, with nothing of those before. Both have the same size.
    pub fn new(frame: &Frame, art: &Art, fast: &Image, right: &Image) -> Self {
        let seen = Judge::seen_part(frame, art);
        let judge = Judge::of_art(&seen, art);
        let size = (fast.width, fast.height);
        let rows: Vec<u32> = (0..size.1).collect();
        let points = in_parallel(&rows, |y| {
            let point = |x| judge.point((x, *y), size).map(|it| (it.id, it.place));
            (0..size.0).map(point).collect::<Vec<_>>()
        });
        let points = points.concat();
        let (columns, rows) = zones_of((size.0 as usize, size.1 as usize));
        let zones: Vec<usize> = (0..columns * rows).collect();
        let near = in_parallel(&zones, |zone| {
            let mut near = BTreeSet::new();
            let pixels = pixels_of_zone(*zone, size.0 as usize);
            for (id, place) in pixels.step_by(3).filter_map(|it| points[it]) {
                near.insert(id);
                near.extend(judge.in_the_light(place));
            }
            near
        });
        let models = frame.models.iter().map(|it| it.item);
        let groups = frame.groups.iter().map(|it| it.model.item);
        let coats = frame.coats.iter().map(|it| it.item);
        let pieces = frame.pieces.iter().map(|it| it.item);
        let items = frame.items.iter().copied().chain(models).chain(groups);
        Self {
            fast: Picture::new(fast),
            right: Picture::new(right),
            camera: frame.camera.clone(),
            items: items.chain(coats).chain(pieces).map(|it| (it.id, it)).collect(),
            points,
            near,
        }
    }

    /// Where the surface of each pixel was in the moment `before`.
    fn way_to(&self, before: &Self) -> Way {
        let (width, height) = self.right.size;
        let aspect = width as f32 / height as f32;
        let pixels: Vec<usize> = (0..width * height).collect();
        in_parallel(&pixels, |pixel| {
            let at = Vec2::new((pixel % width) as f32, (pixel / width) as f32);
            let place = self.points[*pixel].map_or_else(
                || {
                    let part = (at + 0.5) / Vec2::new(width as f32, height as f32) * 2.0 - 1.0;
                    let (start, toward) = ray_of(&self.camera, [part.x, -part.y], aspect);
                    start + toward * BACKGROUND
                },
                |(id, place)| match (before.items.get(&id), self.items.get(&id)) {
                    (Some(old), Some(new)) => moved(place, new, old),
                    _ => place,
                },
            );
            let seen = project(&before.camera, place, aspect);
            seen.map_or(at, |it| (it + 1.0) / 2.0 * Vec2::new(width as f32, height as f32) - 0.5)
        })
    }
}

impl Judge<'_> {
    /// What is between a place and the sun, and between it and the lamps that reach it.
    fn in_the_light(&self, place: Vec3) -> Vec<u64> {
        let sun = Vec3::from(self.frame.sun.direction).normalize_or(Vec3::Y);
        let lamps = self.frame.lamps.iter().filter(|it| it.lamp.shadows).filter_map(|it| {
            let way = Vec3::from(it.item.position) - place;
            (way.length() < it.lamp.reach).then(|| (way.normalize_or(Vec3::Y), way.length()))
        });
        let ways = lamps.chain(self.frame.sun.shadows.then_some((sun, f32::INFINITY)));
        let first = |(toward, far): (Vec3, f32)| {
            let hit = self.hit(place + toward * nudge(place) * 10.0, toward, false, |it| it > 0.5);
            hit.filter(|it| it.place.distance(place) < far).map(|it| it.id)
        };
        ways.filter_map(first).collect()
    }
}

/// A point of `now` where it was with `before`.
fn moved(place: Vec3, now: &Item, before: &Item) -> Vec3 {
    if (now.position, now.rotation, now.size) == (before.position, before.rotation, before.size) {
        return place;
    }
    let own = Quat::from_array(now.rotation).inverse() * (place - Vec3::from(now.position));
    let size = Vec3::from(before.size) / Vec3::from(now.size).max(Vec3::splat(1e-6));
    Quat::from_array(before.rotation) * (own * size) + Vec3::from(before.position)
}

/// The place in the picture of a point, from -1 to 1 to the right and down, unless it is behind.
fn project(camera: &Camera, place: Vec3, aspect: f32) -> Option<Vec2> {
    let eye = Vec3::from(camera.position);
    let front = (Vec3::from(camera.target) - eye).normalize();
    let right = front.cross(Vec3::Y).normalize();
    let way = place - eye;
    let (x, y, away) = (way.dot(right), way.dot(right.cross(front)), way.dot(front));
    let half = match camera.projection {
        Projection::Perspective { fov_degrees } => away * (fov_degrees.to_radians() / 2.0).tan(),
        Projection::Orthographic { height } => height / 2.0,
    };
    (away > NEAR_METRES).then(|| Vec2::new(x / (half * aspect), -y / half))
}

impl Picture {
    /// A little blurred: what jumps within a pixel is not seen.
    fn new(image: &Image) -> Self {
        let size = (image.width as usize, image.height as usize);
        let pixels = image.rgba.as_chunks::<4>().0.iter();
        let levels = pixels.map(|[r, g, b, _]| Vec3::from([*r, *g, *b].map(f32::from))).collect();
        let sharp = Self { size, levels };
        let levels = sharp.each(|x, y| {
            let row = |y: isize| {
                let of = |x: isize| sharp.at(x, y);
                (of(x - 1) + of(x) * 2.0 + of(x + 1)) / 4.0
            };
            (row(y - 1) + row(y) * 2.0 + row(y + 1)) / 4.0
        });
        Self { size, levels }
    }

    fn each<T: Send>(&self, of: impl Fn(isize, isize) -> T + Sync) -> Vec<T> {
        let rows: Vec<usize> = (0..self.size.1).collect();
        let row = |y: &usize| (0..self.size.0).map(|x| of(x as isize, *y as isize)).collect();
        in_parallel(&rows, row).into_iter().flat_map(|it: Vec<T>| it).collect()
    }

    /// Outside there is what is at the edge.
    fn at(&self, x: isize, y: isize) -> Vec3 {
        let inside = |it: isize, size: usize| it.clamp(0, size as isize - 1) as usize;
        self.levels[inside(y, self.size.1) * self.size.0 + inside(x, self.size.0)]
    }

    fn between(&self, at: Vec2) -> Vec3 {
        let start = at.floor();
        let part = at - start;
        let (x, y) = (start.x as isize, start.y as isize);
        let row = |y| self.at(x, y).lerp(self.at(x + 1, y), part.x);
        row(y).lerp(row(y + 1), part.y)
    }

    /// The colours of a pixel and of those around it.
    fn range(&self) -> Vec<[Vec3; 2]> {
        self.each(|x, y| {
            let around = (0..9).map(|it| self.at(x + it % 3 - 1, y + it / 3 - 1));
            around.fold([Vec3::MAX, Vec3::MIN], |[low, high], it| [low.min(it), high.max(it)])
        })
    }
}

fn zones_of((width, height): (usize, usize)) -> (usize, usize) {
    (width / ZONE, height / ZONE)
}

fn pixels_of_zone(zone: usize, width: usize) -> impl Iterator<Item = usize> {
    let columns = width / ZONE;
    let start = zone / columns * ZONE * width + zone % columns * ZONE;
    (0..ZONE * ZONE).map(move |it| start + it / ZONE * width + it % ZONE)
}

/// The root of the mean square of some pixels in each zone.
fn roots(size: (usize, usize), of: impl Fn(usize) -> Vec3) -> Vec<f32> {
    let (columns, rows) = zones_of(size);
    let square = |zone| pixels_of_zone(zone, size.0).map(|it| of(it).length_squared()).sum::<f32>();
    (0..columns * rows).map(|zone| (square(zone) / (3 * ZONE * ZONE) as f32).sqrt()).collect()
}

/// Tells in what the fast pictures of `moments`, which follow each other, move in another way than the right
/// ones. What moves by itself, such as leaves in the wind, moves in both.
pub fn motion(moments: &[Moment]) -> Motion {
    let Some(size) = moments.first().map(|it| it.right.size) else {
        return Motion { faults: Vec::new(), levels: BTreeMap::new() };
    };
    let ways: Vec<Way> = moments.windows(2).map(|it| it[1].way_to(&it[0])).collect();
    let (columns, rows) = zones_of(size);
    let extra = extra_changes(moments, &ways, (columns, rows));
    let left: Vec<Vec<f32>> = (OLDEST..moments.len()).map(|at| trail(moments, &ways, at)).collect();
    let (mut faults, mut levels) = (Vec::new(), BTreeMap::new());
    for kind in [FaultKind::Flicker, FaultKind::Jump, FaultKind::Trail] {
        let (series, first) = if kind == FaultKind::Trail { (&left, OLDEST) } else { (&extra, 1) };
        let value = |zone: usize| {
            let mut values: Vec<f32> = series.iter().map(|it| it[zone]).collect();
            values.sort_by(f32::total_cmp);
            kind.of(&values)
        };
        let values: Vec<f32> = (0..columns * rows).map(value).collect();
        let square = values.iter().map(|it| it * it).sum::<f32>() / values.len().max(1) as f32;
        levels.insert(kind, square.sqrt());
        for zones in together(&values, kind.least(), columns, |zone| owner(moments, zone)) {
            faults.push(fault(moments, kind, (&zones, &values), (series, first)));
        }
    }
    let weight = |it: &Fault| it.levels * (it.zones as f32).sqrt();
    faults.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    Motion { faults, levels }
}

/// For each picture but the first, how much more than it should each zone changed since the one before.
fn extra_changes(
    moments: &[Moment],
    ways: &[Way],
    (columns, rows): (usize, usize),
) -> Vec<Vec<f32>> {
    let change = |of: fn(&Moment) -> &Picture| -> Vec<Vec<f32>> {
        let pairs = moments.windows(2).zip(ways);
        let one = |(pair, way): (&[Moment], &Way)| {
            let (before, now) = (of(&pair[0]), of(&pair[1]));
            roots(now.size, |it| now.levels[it] - before.between(way[it]))
        };
        pairs.map(one).collect()
    };
    let (fast, right) = (change(|it| &it.fast), change(|it| &it.right));
    // The most that it should change there or beside it, at about that time.
    let around = |zone: usize| {
        let (x, y) = (zone % columns, zone / columns);
        let ys = y.saturating_sub(1)..(y + 2).min(rows);
        ys.flat_map(move |y| {
            (x.saturating_sub(1)..(x + 2).min(columns)).map(move |x| y * columns + x)
        })
    };
    let one = |(at, fast): (usize, &Vec<f32>)| {
        let times = &right[at.saturating_sub(BEFORE)..(at + AFTER + 1).min(right.len())];
        let most = |zone| {
            let all = around(zone).flat_map(|zone| times.iter().map(move |it| it[zone]));
            all.fold(0.0, f32::max)
        };
        fast.iter().enumerate().map(|(zone, it)| (it - most(zone)).max(0.0)).collect()
    };
    fast.iter().enumerate().map(one).collect()
}

/// How much of what was before is still seen in each zone of the picture `at`, in levels.
fn trail(moments: &[Moment], ways: &[Way], at: usize) -> Vec<f32> {
    let now = &moments[at];
    let size = now.right.size;
    let range = now.right.range();
    let outside = |it: Vec3, pixel: usize| it - it.clamp(range[pixel][0], range[pixel][1]);
    let off: Vec<Vec3> =
        now.fast.levels.iter().enumerate().map(|(pixel, it)| outside(*it, pixel)).collect();
    let (columns, rows) = zones_of(size);
    let mut most = vec![0.0_f32; columns * rows];
    let mut place = ways[at - 1].clone();
    for older in 1..=OLDEST {
        if older > 1 {
            // Pixel by pixel, because what is between two things is of neither.
            let way = &ways[at - older];
            for place in &mut place {
                let inside = place
                    .round()
                    .clamp(Vec2::ZERO, Vec2::new(size.0 as f32 - 1.0, size.1 as f32 - 1.0));
                let pixel = inside.y as usize * size.0 + inside.x as usize;
                *place += way[pixel] - inside;
            }
        }
        let before = &moments[at - older].right;
        let past: Vec<Vec3> = place
            .iter()
            .enumerate()
            .map(|(pixel, place)| {
                let past = outside(before.between(*place), pixel);
                if past.abs().max_element() > CHANGED { past } else { Vec3::ZERO }
            })
            .collect();
        for (zone, most) in most.iter_mut().enumerate() {
            let (mut all, mut both, mut old) = (0.0, 0.0, 0.0);
            for pixel in pixels_of_zone(zone, size.0) {
                all += off[pixel].length_squared();
                both += off[pixel].dot(past[pixel]);
                old += past[pixel].length_squared();
            }
            let share = (both / old.max(1e-3)).clamp(0.0, 1.0);
            if share * (2.0 * both - share * old) > EXPLAINED * all {
                *most = most.max(share * (old / (3 * ZONE * ZONE) as f32).sqrt());
            }
        }
    }
    most
}

/// What has most of the pixels of a zone during all the pictures.
fn owner(moments: &[Moment], zone: usize) -> Option<u64> {
    let mut counts = BTreeMap::<Option<u64>, u32>::new();
    for moment in moments {
        for pixel in pixels_of_zone(zone, moment.right.size.0) {
            *counts.entry(moment.points[pixel].map(|it| it.0)).or_default() += 1;
        }
    }
    counts.into_iter().max_by_key(|it| it.1).and_then(|it| it.0)
}

/// Zones of at least `least` that touch each other and have the same owner.
fn together(
    values: &[f32],
    least: f32,
    columns: usize,
    owner: impl Fn(usize) -> Option<u64>,
) -> Vec<Vec<usize>> {
    let all = (0..values.len()).filter(|it| values[*it] >= least);
    let mut left: BTreeMap<usize, Option<u64>> = all.map(|it| (it, owner(it))).collect();
    let mut found = Vec::new();
    while let Some((first, of)) = left.pop_first() {
        let mut zones = vec![first];
        let mut next = 0;
        while let Some(zone) = zones.get(next).copied() {
            next += 1;
            let is_beside = |other: usize| {
                (other % columns).abs_diff(zone % columns) <= 1
                    && (other / columns).abs_diff(zone / columns) <= 1
            };
            zones.extend(
                left.extract_if(.., |it, owner| *owner == of && is_beside(*it)).map(|it| it.0),
            );
        }
        found.push(zones);
    }
    found
}

fn fault(
    moments: &[Moment],
    kind: FaultKind,
    (zones, values): (&[usize], &[f32]),
    (series, first): (&[Vec<f32>], usize),
) -> Fault {
    let (width, columns) = (moments[0].right.size.0, moments[0].right.size.0 / ZONE);
    let worst = zones.iter().copied().max_by(|a, b| values[*a].total_cmp(&values[*b]));
    let worst = worst.unwrap_or_default();
    let levels = values[worst];
    let of = |it: usize| [it % columns, it / columns].map(|it| (it * ZONE) as u32);
    let pixels = zones.iter().fold([u32::MAX, u32::MAX, 0, 0], |[left, top, right, bottom], it| {
        let [x, y] = of(*it);
        let side = ZONE as u32;
        [left.min(x), top.min(y), right.max(x + side), bottom.max(y + side)]
    });
    // Of all its zones, because what moves takes a jump from one to the next.
    let most = series.iter().map(|it| zones.iter().map(|zone| it[*zone]).fold(0.0, f32::max));
    let most: Vec<f32> = most.collect();
    let bad = most.iter().enumerate().filter(|(_, it)| **it >= levels / 2.0);
    let pictures: Vec<usize> = bad.map(|(at, _)| at + first).collect();
    let at = most.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |it| it.0 + first);
    let thing = owner(moments, worst);
    let has_moved = |id: &u64| {
        let place = |it: &Moment| it.items.get(id).map(|it| (it.position, it.rotation, it.size));
        moments.windows(2).any(|it| place(&it[0]) != place(&it[1]))
    };
    let mut near = BTreeMap::<u64, u32>::new();
    for moment in &moments[at.saturating_sub(OLDEST)..=at] {
        let ids = zones.iter().flat_map(|zone| &moment.near[*zone]);
        ids.for_each(|id| *near.entry(*id).or_default() += 1);
    }
    near.retain(|id, _| Some(*id) != thing && has_moved(id));
    let points = pixels_of_zone(worst, width).filter_map(|it| moments[at].points[it]);
    let points: Vec<Vec3> = points.filter(|it| Some(it.0) == thing).map(|it| it.1).collect();
    Fault {
        kind,
        thing,
        mover: near.into_iter().max_by_key(|it| it.1).map(|it| it.0),
        levels,
        zones: zones.len(),
        pixels,
        place: (!points.is_empty()).then(|| points.iter().sum::<Vec3>() / points.len() as f32),
        pictures,
    }
}
