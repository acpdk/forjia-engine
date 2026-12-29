use forja_assets::in_parallel;
use forja_judge::Space;
use glam::{Vec2, Vec3};

use crate::thing::Thing;

/// Nearer than this two things touch.
pub(crate) const TOUCH: f32 = 0.012;
/// Most points of a model that are looked at.
const POINTS: usize = 500;
const FAR: f32 = 100.0;
/// From how far inside a ray starts, to notice what is a little sunk.
const LIFT: f32 = 0.12;

const SIDES: [Vec3; 6] = [Vec3::NEG_Y, Vec3::Y, Vec3::NEG_X, Vec3::X, Vec3::NEG_Z, Vec3::Z];

/// How one thing is with the others.
#[derive(Clone, Debug, Default)]
pub(crate) struct Contacts {
    /// What is under it, and the metres that it would fall; below 0, how deep it is in it.
    pub(crate) under: Option<(usize, f32)>,
    /// What is over it, in the same way.
    pub(crate) over: Option<(usize, f32)>,
    /// The nearest thing on any side, with the metres between them.
    pub(crate) nearest: Option<(usize, f32)>,
    /// What it goes into, and how deep.
    pub(crate) into: Vec<(usize, f32)>,
    /// What shares a surface with it, seen from the same side.
    pub(crate) flush: Vec<usize>,
    /// All of it is inside this other thing.
    pub(crate) hidden_in: Option<usize>,
    /// All that it touches.
    pub(crate) touches: Vec<usize>,
    /// How far its middle is from being over what it stands on, when nothing else holds it.
    pub(crate) leans: Option<f32>,
}

impl Contacts {
    /// The same with the numbers that the things have in another list.
    fn renamed(&self, name: impl Fn(usize) -> Option<usize>) -> Option<Self> {
        let pair = |it: Option<(usize, f32)>| match it {
            Some((thing, gap)) => name(thing).map(|it| Some((it, gap))),
            None => Some(None),
        };
        let all = |it: &[usize]| it.iter().map(|it| name(*it)).collect::<Option<Vec<_>>>();
        Some(Self {
            under: pair(self.under)?,
            over: pair(self.over)?,
            nearest: pair(self.nearest)?,
            into: self.into.iter().map(|it| Some((name(it.0)?, it.1))).collect::<Option<_>>()?,
            flush: all(&self.flush)?,
            hidden_in: match self.hidden_in {
                Some(it) => Some(name(it)?),
                None => None,
            },
            touches: all(&self.touches)?,
            leans: self.leans,
        })
    }
}

/// What was looked at before a change, to look again only at what the change may alter.
pub(crate) struct Before<'a> {
    pub(crate) raw: &'a [Contacts],
    /// The number that each thing of now had. Nothing for a new or changed one.
    pub(crate) was: &'a [Option<usize>],
}

impl Before<'_> {
    /// What is known of each thing that the change cannot have altered.
    fn kept(&self, bounds: &[[Vec3; 2]]) -> Vec<Option<Contacts>> {
        let mut now: Vec<Option<usize>> = vec![None; self.raw.len()];
        for (index, was) in self.was.iter().enumerate() {
            if let Some(was) = was {
                now[*was] = Some(index);
            }
        }
        let changed: Vec<usize> = (0..bounds.len()).filter(|it| self.was[*it].is_none()).collect();
        let known = |index: usize| {
            let raw = &self.raw[self.was[index]?];
            let raw = raw.renamed(|it| now[it])?;
            (!changed.iter().any(|it| is_in_line(bounds[index], bounds[*it]))).then_some(raw)
        };
        (0..bounds.len()).map(known).collect()
    }
}

/// Whether a ray along an axis can go from one box to the other.
fn is_in_line(a: [Vec3; 2], b: [Vec3; 2]) -> bool {
    let meets = (a[0] - 0.02).cmple(b[1]) & (b[0] - 0.02).cmple(a[1]);
    meets.bitmask().count_ones() >= 2
}

/// How far a point is from the shape around others, seen from above. Below 0 it is in it.
fn outside(point: Vec2, feet: &[Vec2]) -> f32 {
    // The way in which all of the feet are farthest behind the point.
    (0..32)
        .map(|it| {
            let way = Vec2::from_angle(it as f32 * std::f32::consts::TAU / 32.0);
            feet.iter().map(|it| (point - *it).dot(way)).fold(f32::INFINITY, f32::min)
        })
        .fold(f32::NEG_INFINITY, f32::max)
}

/// The middle of the surface of a thing.
fn middle_of(thing: &Thing) -> Vec3 {
    let part = |[a, b, c]: &[Vec3; 3]| ((*b - *a).cross(*c - *a).length(), (*a + *b + *c) / 3.0);
    let (whole, sum) = thing
        .triangles
        .iter()
        .map(part)
        .fold((0.0, Vec3::ZERO), |(whole, sum), (area, at)| (whole + area, sum + at * area));
    if whole > 0.0 { sum / whole } else { thing.place }
}

/// Points of the surface of a thing and where the surface looks there.
fn points_of(thing: &Thing) -> Vec<(Vec3, Vec3)> {
    let normal = |[a, b, c]: &[Vec3; 3]| (*b - *a).cross(*c - *a).normalize_or_zero();
    if thing.model.is_none() && thing.triangles.len() == 12 {
        let face = |side: Vec3| {
            let (u, v) = if side.x != 0.0 {
                (Vec3::Y, Vec3::Z)
            } else if side.y != 0.0 {
                (Vec3::X, Vec3::Z)
            } else {
                (Vec3::X, Vec3::Y)
            };
            let steps = |axis: Vec3| {
                let count = ((axis * thing.size).length() / 0.15).ceil().clamp(5.0, 9.0) as u32;
                // Not the edge itself, where the neighbour begins.
                (0..count).map(move |it| (it as f32 / (count - 1) as f32 - 0.5) * 0.992)
            };
            let points =
                steps(u).flat_map(move |a| steps(v).map(move |b| side / 2.0 + u * a + v * b));
            points
                .map(move |it| (thing.place + thing.turn * (it * thing.size), thing.turn * side))
                .collect::<Vec<_>>()
        };
        return SIDES.into_iter().flat_map(face).collect();
    }
    let all = thing.triangles.iter().map(|it| ((it[0] + it[1] + it[2]) / 3.0, normal(it)));
    let step = thing.triangles.len().div_ceil(POINTS).max(1);
    let mut found: Vec<_> = all.step_by(step).collect();
    // What it stands on is touched by its lowest points, which a few of many triangles may miss.
    for side in SIDES {
        let mut ends: Vec<_> =
            thing.triangles.iter().flat_map(|it| it.map(|p| (p, normal(it)))).collect();
        let kept = 40.min(ends.len());
        if kept > 0 {
            ends.select_nth_unstable_by(kept - 1, |a, b| b.0.dot(side).total_cmp(&a.0.dot(side)));
        }
        found.extend(ends.into_iter().take(kept));
    }
    found
}

/// How each thing is with the others, as seen from itself alone.
pub(crate) fn contacts_of(things: &[Thing], before: Option<&Before<'_>>) -> Vec<Contacts> {
    let bounds: Vec<[Vec3; 2]> = things.iter().map(Thing::bounds).collect();
    let kept = before.map_or_else(|| vec![None; things.len()], |it| it.kept(&bounds));
    let open: Vec<usize> = (0..things.len()).filter(|it| kept[*it].is_none()).collect();
    let is_met = |it: usize| open.iter().any(|own| is_in_line(bounds[it], bounds[*own]));
    let space = Space::new(
        things
            .iter()
            .enumerate()
            .map(|(index, it)| if is_met(index) { it.triangles.as_slice() } else { &[] }),
    );
    let work: Vec<(usize, Option<Contacts>)> = kept.into_iter().enumerate().collect();
    in_parallel(&work, |(own, kept)| {
        kept.clone().unwrap_or_else(|| look(&space, things, *own, &things[*own]))
    })
}

/// The same when each contact is known by both of the things.
pub(crate) fn shared(raw: &[Contacts]) -> Vec<Contacts> {
    let mut found = raw.to_vec();
    // A large thing may have no point where a small one touches it.
    for own in 0..found.len() {
        for (other, depth) in found[own].into.clone() {
            if found[other].into.iter().all(|it| it.0 != own) {
                found[other].into.push((own, depth));
            }
        }
        if let Some((other, gap)) = found[own].nearest
            && found[other].nearest.is_none_or(|it| it.1.abs() > gap.abs())
        {
            found[other].nearest = Some((own, gap));
        }
        // The same for what is over and under.
        if let Some((other, gap)) = found[own].over
            && found[other].under.is_none_or(|it| it.1 > gap)
        {
            found[other].under = Some((own, gap));
        }
        if let Some((other, gap)) = found[own].under
            && found[other].over.is_none_or(|it| it.1 > gap)
        {
            found[other].over = Some((own, gap));
        }
        for other in found[own].touches.clone() {
            if !found[other].touches.contains(&own) {
                found[other].touches.push(own);
            }
        }
        for other in found[own].flush.clone() {
            if !found[other].flush.contains(&own) {
                found[other].flush.push(own);
            }
        }
    }
    found
}

fn look(space: &Space, things: &[Thing], own: usize, thing: &Thing) -> Contacts {
    let points = points_of(thing);
    let mut found = Contacts::default();
    if points.is_empty() {
        return found;
    }
    let bounds = thing.bounds();
    let extent = bounds[1] - bounds[0];
    let others = |it: usize| it != own;
    let mut feet: Vec<Vec2> = Vec::new();
    let mut is_held = false;
    for side in SIDES {
        let lift = (extent.dot(side.abs()) * 0.45).min(LIFT);
        let mut best: Option<(usize, f32)> = None;
        for (point, normal) in
            points.iter().filter(|it| it.1.dot(side) > 0.3 || thing.model.is_some())
        {
            if normal.dot(side) < -0.2 {
                continue;
            }
            let Some(hit) = space.first(*point - side * lift, side, FAR, others) else { continue };
            // It began inside another: that is told as `into`.
            let gap = hit.distance - lift;
            if !hit.leaves && gap < TOUCH {
                if !found.touches.contains(&hit.thing) {
                    found.touches.push(hit.thing);
                }
                if side == Vec3::NEG_Y {
                    feet.push(Vec2::new(point.x, point.z));
                } else {
                    is_held = true;
                }
            }
            if !hit.leaves && best.is_none_or(|it| gap < it.1) {
                best = Some((hit.thing, gap));
            }
        }
        if side == Vec3::NEG_Y {
            found.under = best;
        }
        if side == Vec3::Y {
            found.over = best;
        }
        if let Some(best) = best
            && found.nearest.is_none_or(|it| best.1.abs() < it.1.abs())
        {
            found.nearest = Some(best);
        }
    }
    let mut inside: Vec<(usize, usize)> = Vec::new();
    for (point, normal) in &points {
        // Not on the very surface, where what is outside and inside is chance.
        let start = *point - *normal * 0.002 + (thing.place - *point).normalize_or_zero() * 0.003;
        // In a thing, every way leads out of it. The shortest one is how deep the point is.
        let mut candidates: Vec<(usize, f32, u32)> = Vec::new();
        for side in SIDES {
            let Some(hit) = space.first(start, side, FAR, others) else { continue };
            if hit.leaves {
                match candidates.iter_mut().find(|it| it.0 == hit.thing) {
                    Some(it) => *it = (it.0, it.1.min(hit.distance), it.2 + 1),
                    None => candidates.push((hit.thing, hit.distance, 1)),
                }
            }
        }
        for (other, depth, _) in candidates.into_iter().filter(|it| it.2 >= 4) {
            match found.into.iter_mut().find(|it| it.0 == other) {
                Some(it) => it.1 = it.1.max(depth),
                None => found.into.push((other, depth)),
            }
            match inside.iter_mut().find(|it| it.0 == other) {
                Some(it) => it.1 += 1,
                None => inside.push((other, 1)),
            }
        }
        let outside = *point + *normal * 0.004;
        let toward = -*normal;
        if thing.model.is_none()
            && normal.length_squared() > 0.5
            && let Some(hit) = space.first(outside, toward, 0.0065, others)
            && !hit.leaves
            && hit.distance > 0.0015
            && !found.flush.contains(&hit.thing)
            && things[hit.thing].model.is_none()
            // Something else may cover both.
            && space.first(outside, *normal, 0.02, |_| true).is_none()
        {
            found.flush.push(hit.thing);
        }
    }
    found.into.retain(|it| it.1 > 0.004);
    for other in found.into.iter().map(|it| it.0).chain(found.flush.iter().copied()) {
        if !found.touches.contains(&other) {
            found.touches.push(other);
        }
    }
    if !feet.is_empty() && !is_held && found.into.is_empty() {
        let middle = middle_of(thing);
        let over = outside(Vec2::new(middle.x, middle.z), &feet);
        found.leans = (over > 0.01 + extent.x.min(extent.z) * 0.05).then_some(over);
    }
    let all = |it: &&(usize, usize)| it.1 == points.len();
    found.hidden_in = inside.iter().find(all).map(|it| it.0);
    found
}
