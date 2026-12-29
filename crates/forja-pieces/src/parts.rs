//! Fills a thing of any shape with solids that have no hollows, for the physics of what moves.
//!
//! Everything starts as one solid around the whole thing. While one of them covers too much air, it is
//! cut in two through the deepest place of that air.

use forja_work::in_parallel;
use glam::Vec3;

use crate::Cell;

/// Most solids that a thing is filled with. Each one costs time in every step.
const MAX_PARTS: usize = 16;
/// Air this deep may stay covered, as a share of the longest side of the thing.
const DEPTH: f32 = 0.02;
/// How far a flat side may stay from the corners that it covers, as a share of the same.
const LOOSE: f32 = 0.005;
/// Most flat sides of a solid.
const MAX_SIDES: usize = 28;
/// A cut is worth it when no more than this share of the air stays covered.
const WORTH: f32 = 0.6;
/// Places along the longest side where the air is looked for.
const PLACES: f32 = 44.0;
/// Thinner than this share of the longest side, a part is left out.
const THINNEST: f32 = 0.002;

/// What is on one side of every cut so far.
#[derive(Clone)]
struct Part {
    low: Vec3,
    high: Vec3,
    surface: Vec<[Vec3; 3]>,
    /// The air in its space, with how deep it is.
    air: Vec<(Vec3, f32)>,
    cell: Cell,
}

/// The solids that together fill what `triangles` close. `depths` says how far places are from the
/// surface, less than 0 inside, all of them at once.
pub fn parts_of(
    corners: &[Vec3],
    triangles: &[[u32; 3]],
    depths: &(dyn Fn(&[Vec3]) -> Vec<f32> + Sync),
) -> Vec<Cell> {
    let corner = |index: u32| corners.get(index as usize).copied();
    let surface =
        triangles.iter().filter_map(|[a, b, c]| Some([corner(*a)?, corner(*b)?, corner(*c)?]));
    let low = corners.iter().copied().reduce(Vec3::min).unwrap_or_default();
    let high = corners.iter().copied().reduce(Vec3::max).unwrap_or_default();
    let size = (high - low).max_element();
    let mut whole = Part {
        low,
        high,
        surface: surface.collect(),
        air: air_in(low, high, depths),
        cell: Cell::default(),
    };
    whole.close(size, depths);
    let mut parts = vec![whole];
    while parts.len() < MAX_PARTS {
        let worst =
            parts.iter().enumerate().filter_map(|(index, part)| Some((index, part.deepest()?)));
        let worst = worst.max_by(|one, other| one.1.1.total_cmp(&other.1.1));
        let Some((index, (place, depth))) = worst else { break };
        if depth < size * DEPTH {
            break;
        }
        let part = parts.swap_remove(index);
        let halves = part.cuts(place, size, depths);
        let covered: Vec<f32> = halves.iter().map(|it| air_of(it)).collect();
        let is_enough = covered.iter().any(|it| *it < air_of(std::slice::from_ref(&part)) * WORTH);
        // A ring still covers its hole when it is cut once: what counts then is the cut after.
        let covered = if is_enough {
            covered
        } else {
            halves.iter().map(|it| after(it, size, depths)).collect()
        };
        let best = halves.into_iter().zip(covered).min_by(|one, other| one.1.total_cmp(&other.1));
        parts.extend(best.map(|(halves, _)| halves).unwrap_or_default());
    }
    parts.into_iter().map(|part| part.cell).collect()
}

/// How much air some parts cover: the more, the deeper it is.
fn air_of(parts: &[Part]) -> f32 {
    parts.iter().flat_map(|it| &it.air).map(|(_, depth)| *depth).sum()
}

/// What `halves` will cover after the best cut of each one.
fn after(halves: &[Part], size: f32, depths: &(dyn Fn(&[Vec3]) -> Vec<f32> + Sync)) -> f32 {
    let best = |half: &Part| {
        let Some((place, _)) = half.deepest() else { return 0.0 };
        let cuts = half.cuts(place, size, depths);
        cuts.iter().map(|it| air_of(it)).fold(f32::INFINITY, f32::min)
    };
    halves.iter().map(best).sum()
}

fn air_in(low: Vec3, high: Vec3, depths: &dyn Fn(&[Vec3]) -> Vec<f32>) -> Vec<(Vec3, f32)> {
    let step = (high - low).max_element() / PLACES;
    let count = ((high - low) / step).floor().max(Vec3::ONE).as_uvec3();
    let start = low + ((high - low) - (count.as_vec3() - 1.0) * step) / 2.0;
    let mut places = Vec::new();
    for z in 0..count.z {
        for y in 0..count.y {
            let along = |x: u32| start + Vec3::new(x as f32, y as f32, z as f32) * step;
            places.extend((0..count.x).map(along));
        }
    }
    let found = depths(&places);
    places.into_iter().zip(found).filter(|(_, depth)| *depth > 0.0).collect()
}

impl Part {
    fn deepest(&self) -> Option<(Vec3, f32)> {
        self.air.iter().copied().max_by(|one, other| one.1.total_cmp(&other.1))
    }

    /// Finds the solid around it, and forgets the air that is outside.
    fn close(&mut self, size: f32, depths: &dyn Fn(&[Vec3]) -> Vec<f32>) {
        let mut points: Vec<Vec3> = self.surface.iter().flatten().copied().collect();
        // Where three cuts meet inside the thing there is no surface.
        let ends: Vec<Vec3> = (0..8_u32)
            .map(|it| {
                let side = |bit: u32, low: f32, high: f32| if it & bit == 0 { low } else { high };
                let (low, high) = (self.low, self.high);
                Vec3::new(side(1, low.x, high.x), side(2, low.y, high.y), side(4, low.z, high.z))
            })
            .collect();
        points.extend(ends.iter().zip(depths(&ends)).filter(|(_, it)| *it < 0.0).map(|it| it.0));
        points.sort_by(|a, b| {
            a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)).then(a.z.total_cmp(&b.z))
        });
        points.dedup();
        self.cell = around(&points, size);
        let sides: Vec<_> = self
            .cell
            .faces
            .iter()
            .filter_map(|face| Some((face.normal, face.normal.dot(*face.corners.first()?))))
            .collect();
        self.air
            .retain(|(place, _)| sides.iter().all(|(normal, reach)| normal.dot(*place) < *reach));
    }

    /// Cut in two through `place`, across each axis.
    fn cuts(
        &self,
        place: Vec3,
        size: f32,
        depths: &(dyn Fn(&[Vec3]) -> Vec<f32> + Sync),
    ) -> Vec<Vec<Self>> {
        in_parallel(&Vec3::AXES, |axis| self.cut(*axis, place, size, depths))
    }

    fn cut(
        &self,
        axis: Vec3,
        place: Vec3,
        size: f32,
        depths: &dyn Fn(&[Vec3]) -> Vec<f32>,
    ) -> Vec<Self> {
        let at = axis.dot(place);
        let [mut below, mut above] = [self.clone(), self.clone()];
        let moved = |corner: Vec3| corner * (1.0 - axis) + place * axis;
        below.high = moved(below.high);
        above.low = moved(above.low);
        below.surface = clipped(&self.surface, |it| axis.dot(it) - at);
        above.surface = clipped(&self.surface, |it| at - axis.dot(it));
        below.air.retain(|(it, _)| axis.dot(*it) <= at);
        above.air.retain(|(it, _)| axis.dot(*it) > at);
        let mut halves = vec![below, above];
        halves.iter_mut().for_each(|it| it.close(size, depths));
        halves.retain(|it| !it.cell.faces.is_empty());
        halves
    }
}

/// The triangles where `out` is not above 0. Those across it lose what is beyond.
fn clipped(surface: &[[Vec3; 3]], out: impl Fn(Vec3) -> f32) -> Vec<[Vec3; 3]> {
    let mut kept = Vec::with_capacity(surface.len() / 2);
    for triangle in surface {
        let far = triangle.map(&out);
        if far.iter().all(|it| *it <= 0.0) {
            kept.push(*triangle);
            continue;
        }
        if far.iter().all(|it| *it > 0.0) {
            continue;
        }
        let mut corners = Vec::with_capacity(4);
        let all = triangle.iter().zip(far);
        for ((a, out_a), (b, out_b)) in all.clone().zip(all.cycle().skip(1)) {
            if out_a <= 0.0 {
                corners.push(*a);
            }
            if (out_a <= 0.0) != (out_b <= 0.0) {
                corners.push(a + (b - a) * (out_a / (out_a - out_b)));
            }
        }
        if let [first, rest @ ..] = &corners[..] {
            kept.extend(rest.iter().zip(rest.iter().skip(1)).map(|(b, c)| [*first, *b, *c]));
        }
    }
    kept
}

/// A solid without hollows around `points`, almost as tight as it can be. Nothing when they are flat.
fn around(points: &[Vec3], size: f32) -> Cell {
    let low = points.iter().copied().reduce(Vec3::min).unwrap_or_default();
    let high = points.iter().copied().reduce(Vec3::max).unwrap_or_default();
    if (high - low).min_element() < size * THINNEST {
        return Cell::default();
    }
    let middle = low.midpoint(high);
    let points: Vec<Vec3> = points.iter().map(|it| it - middle).collect();
    let mut cell = Cell::cuboid(high - low, true);
    // The gap under each corner, which stays the same until the corner is cut away.
    let mut known: Vec<(Vec3, Option<Gap>)> = Vec::new();
    while cell.faces.len() < MAX_SIDES {
        let corners = cell.exact_points();
        known.retain(|(corner, _)| corners.contains(corner));
        for corner in corners {
            if known.iter().all(|(it, _)| *it != corner) {
                known.push((corner, gap_under(corner, &points)));
            }
        }
        let widest = known.iter().filter_map(|(_, gap)| *gap);
        let widest = widest.max_by(|one, other| one.wide.total_cmp(&other.wide));
        let Some(gap) = widest.filter(|it| it.wide > size * LOOSE) else { break };
        cell.cut(gap.normal, gap.reach, true);
        // One that the cut did not take because of rounding would be cut for ever.
        known
            .iter_mut()
            .filter(|it| it.1.is_some_and(|it| it.normal == gap.normal))
            .for_each(|it| it.1 = None);
    }
    for corner in cell.faces.iter_mut().flat_map(|face| &mut face.corners) {
        *corner += middle;
    }
    cell
}

/// A plane that touches what a solid is around, under one of its corners.
#[derive(Clone, Copy)]
struct Gap {
    normal: Vec3,
    /// From the origin to the plane.
    reach: f32,
    /// From the plane to the corner.
    wide: f32,
}

/// The plane that touches `points` and is farthest under `corner`.
fn gap_under(corner: Vec3, points: &[Vec3]) -> Option<Gap> {
    const TRIES: usize = 12;
    let nearest = |one: &&Vec3, other: &&Vec3| {
        one.distance_squared(corner).total_cmp(&other.distance_squared(corner))
    };
    // A place inside the solid that comes nearer to the corner in each try.
    let mut inside = *points.iter().min_by(nearest)?;
    let mut best: Option<Gap> = None;
    for _ in 0..TRIES {
        let Some(normal) = (corner - inside).try_normalize() else { break };
        let (mut reach, mut farthest) = (f32::NEG_INFINITY, inside);
        for point in points {
            let far = normal.dot(*point);
            if far > reach {
                (reach, farthest) = (far, *point);
            }
        }
        let wide = normal.dot(corner) - reach;
        if best.is_none_or(|it| wide > it.wide) {
            best = Some(Gap { normal, reach, wide });
        }
        let way = farthest - inside;
        let share = (corner - inside).dot(way) / way.length_squared().max(f32::MIN_POSITIVE);
        if share <= 1e-4 {
            break;
        }
        inside += way * share.min(1.0);
    }
    best.filter(|it| it.wide > 0.0)
}
