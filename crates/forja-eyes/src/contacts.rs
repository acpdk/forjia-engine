use forja_judge::Space;
use glam::Vec3;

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

/// How each thing is with the others.
pub(crate) fn contacts_of(things: &[Thing]) -> Vec<Contacts> {
    let space = Space::new(things.iter().map(|it| it.triangles.as_slice()));
    let mut found: Vec<Contacts> =
        things.iter().enumerate().map(|(own, thing)| look(&space, things, own, thing)).collect();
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
    let all = |it: &&(usize, usize)| it.1 == points.len();
    found.hidden_in = inside.iter().find(all).map(|it| it.0);
    found
}
