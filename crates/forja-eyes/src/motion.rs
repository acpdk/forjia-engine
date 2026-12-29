use std::collections::BTreeMap;

use forja_assets::in_parallel;
use forja_judge::Space;
use glam::{Quat, Vec3};

use crate::rules::Break;
use crate::thing::Thing;

/// Where something was at a tick.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    /// The tick.
    pub tick: u64,
    /// Its centre.
    pub place: Vec3,
    /// How it was turned.
    pub turn: Quat,
}

/// What something that moves did.
#[derive(Clone, Debug)]
pub struct Walk {
    /// Its name.
    pub id: String,
    /// Where it was, in order.
    pub moments: Vec<Moment>,
}

/// Ticks in a row in which something happens.
struct Span {
    from: u64,
    to: u64,
    most: f32,
}

fn spans(marks: impl Iterator<Item = (u64, Option<f32>)>) -> Vec<Span> {
    let mut found: Vec<Span> = Vec::new();
    let mut is_open = false;
    for (tick, value) in marks {
        match (value, found.last_mut().filter(|_| is_open)) {
            (Some(value), Some(span)) => (span.to, span.most) = (tick, span.most.max(value)),
            (Some(value), None) => found.push(Span { from: tick, to: tick, most: value }),
            (None, _) => {}
        }
        is_open = value.is_some();
    }
    found
}

/// Tells how each thing moves and what is wrong with it.
pub(crate) fn tell(
    things: &[Thing],
    walks: &[Walk],
    seconds: f32,
) -> (Vec<String>, Vec<Break>, BTreeMap<usize, f32>) {
    let still: Vec<usize> = (0..things.len()).filter(|it| !things[*it].moves).collect();
    // Only what is near the ways, or under them.
    let ways: Vec<[Vec3; 2]> = walks
        .iter()
        .filter_map(|walk| {
            let room = things.iter().find(|it| it.id == walk.id)?.size.max_element();
            let [low, high] = crate::thing::around(walk.moments.iter().map(|it| it.place));
            Some([low - Vec3::new(room, 50.0, room), high + room])
        })
        .collect();
    let bounds: Vec<[Vec3; 2]> = still.iter().map(|it| things[*it].bounds()).collect();
    let is_met = |[low, high]: [Vec3; 2]| {
        ways.iter().any(|way| low.cmple(way[1]).all() && way[0].cmple(high).all())
    };
    let space =
        Space::new(still.iter().zip(&bounds).map(|(it, bounds)| {
            if is_met(*bounds) { things[*it].triangles.as_slice() } else { &[] }
        }));
    let all =
        in_parallel(walks, |walk| follow(things, walks, (&still, &bounds), &space, walk, seconds));
    let (mut told, mut breaks) = (Vec::new(), Vec::new());
    let mut by_thing = BTreeMap::new();
    let mut speeds: BTreeMap<String, Vec<(usize, f32)>> = BTreeMap::new();
    for Followed { own, line, wrong, speed } in all.into_iter().flatten() {
        told.push(line);
        by_thing.insert(own, speed);
        breaks.extend(wrong);
        let animation = things[own].traits.iter().find(|it| it.0 == "animation");
        if let Some((_, animation)) = animation {
            let model = things[own].model.as_deref().unwrap_or_default();
            speeds.entry(format!("{model} {animation}")).or_default().push((own, speed));
        }
    }
    // Feet slide when one goes at another speed with the same steps.
    for alike in speeds.values().filter(|it| it.len() >= 4) {
        for (own, speed) in alike {
            let others = alike.iter().filter(|it| it.0 != *own).map(|it| it.1);
            let (low, high) =
                others.fold((f32::INFINITY, 0.0_f32), |(a, b), it| (a.min(it), b.max(it)));
            if *speed < low / 1.5 || *speed > high * 1.5 {
                breaks.push(Break {
                    thing: *own,
                    rule: "speed",
                    with: Vec::new(),
                    why: format!(
                        "goes at {speed:.2} m/s and the others with the same steps between {low:.2} and {high:.2}"
                    ),
                    mend: None,
                });
            }
        }
    }
    (told, breaks, by_thing)
}

struct Followed {
    own: usize,
    line: String,
    wrong: Vec<Break>,
    speed: f32,
}

fn follow(
    things: &[Thing],
    walks: &[Walk],
    (still, bounds): (&[usize], &[[Vec3; 2]]),
    space: &Space,
    walk: &Walk,
    seconds: f32,
) -> Option<Followed> {
    let own = things.iter().position(|it| it.id == walk.id)?;
    let thing = &things[own];
    let mut wrong: Vec<(&'static str, Vec<usize>, String)> = Vec::new();
    let steps: Vec<(&Moment, &Moment)> =
        walk.moments.iter().zip(walk.moments.iter().skip(1)).collect();
    let speed = |(a, b): &(&Moment, &Moment)| {
        a.place.distance(b.place) / ((b.tick - a.tick) as f32 * seconds)
    };
    let mut speeds: Vec<f32> = steps.iter().map(speed).collect();
    speeds.sort_by(f32::total_cmp);
    let usual = speeds.get(speeds.len() / 2).copied().unwrap_or_default();
    for (a, b) in steps.iter().filter(|it| speed(it) > usual * 3.0 + 0.5).take(2) {
        wrong.push((
            "jump",
            Vec::new(),
            format!("jumps {:.2} m at tick {}", a.place.distance(b.place), b.tick),
        ));
    }
    // How it looks while it goes.
    let off: Vec<(u64, f32)> = steps
        .iter()
        .filter_map(|(a, b)| {
            let way = b.place - a.place;
            let flat = Vec3::new(way.x, 0.0, way.z);
            let front = b.turn * Vec3::Z;
            let between = Vec3::new(front.x, 0.0, front.z).angle_between(flat).to_degrees();
            (flat.length() > 0.3 * way.length() && way.length() > 0.001)
                .then_some((b.tick, between))
        })
        .collect();
    let mut angles: Vec<f32> = off.iter().map(|it| it.1).collect();
    angles.sort_by(f32::total_cmp);
    let looks = angles.get(angles.len() / 2).copied().unwrap_or_default();
    if looks > 15.0 {
        wrong.push((
            "way",
            Vec::new(),
            format!("goes {looks:.0} degrees away from where it looks"),
        ));
    }
    // What it goes through: its middle part, because arms and clothes pass near things.
    for (local, it) in still.iter().enumerate() {
        let other = &things[*it];
        let [low, high] = bounds[local];
        let reach = thing.size.max_element();
        if !walk.moments.iter().any(|m| m.place.clamp(low, high).distance(m.place) < reach) {
            continue;
        }
        let marks =
            walk.moments.iter().map(|m| (m.tick, depth_in(space, [low, high], local, thing, m)));
        for span in spans(marks).into_iter().filter(|it| it.most > 0.02).take(2) {
            wrong.push((
                "through",
                vec![*it],
                format!("goes through {} at ticks {}-{}", other.id, span.from, span.to),
            ));
        }
    }
    // What is under its feet.
    let half = thing.size.y / 2.0;
    let gap = |m: &Moment| {
        let lift = half.min(0.3);
        let start = m.place - Vec3::Y * (half - lift);
        space.first(start, Vec3::NEG_Y, 50.0, |_| true).map(|it| it.distance - lift)
    };
    let gaps: Vec<(u64, f32)> =
        walk.moments.iter().map(|m| (m.tick, gap(m).unwrap_or(f32::INFINITY))).collect();
    let rises = steps.iter().any(|(a, b)| (b.place.y - a.place.y).abs() > 0.001);
    if !rises {
        for span in
            spans(gaps.iter().map(|it| (it.0, (it.1 > 0.03).then_some(it.1)))).into_iter().take(2)
        {
            wrong.push((
                "above",
                Vec::new(),
                format!(
                    "floats up to {:.2} m over the ground at ticks {}-{}",
                    span.most, span.from, span.to
                ),
            ));
        }
        for span in
            spans(gaps.iter().map(|it| (it.0, (it.1 < -0.03).then_some(-it.1)))).into_iter().take(2)
        {
            wrong.push((
                "sunk",
                Vec::new(),
                format!(
                    "is up to {:.2} m in the ground at ticks {}-{}",
                    span.most, span.from, span.to
                ),
            ));
        }
    }
    // Who it meets.
    for other in walks.iter().filter(|it| it.id < walk.id) {
        let Some(met) = things.iter().position(|it| it.id == other.id) else { continue };
        let it = &things[met];
        let room = (thing.size.x.min(thing.size.z) + it.size.x.min(it.size.z)) * 0.4;
        let marks = walk.moments.iter().zip(&other.moments).map(|(a, b)| {
            let by = a.place - b.place;
            let flat = Vec3::new(by.x, 0.0, by.z).length();
            (
                a.tick,
                (flat < room && by.y.abs() < (thing.size.y + it.size.y) * 0.45)
                    .then_some(room - flat),
            )
        });
        for span in spans(marks).into_iter().take(1) {
            wrong.push((
                "through",
                vec![met],
                format!("goes through {} at ticks {}-{}", other.id, span.from, span.to),
            ));
        }
    }
    let animation = thing.traits.iter().find(|it| it.0 == "animation").map(|it| it.1.as_str());
    let plays = animation.map(|it| format!(", plays {it}")).unwrap_or_default();
    let ends = walk.moments.iter().map(|it| it.place);
    let [low, high] = crate::thing::around(ends);
    let line = format!(
        "{}: {usual:.2} m/s{plays}, looks {looks:.0} degrees from its way, between {} and {}",
        walk.id,
        crate::rules::metres(low),
        crate::rules::metres(high)
    );
    if animation.is_some_and(|it| it.contains("idle")) && usual > 0.1 {
        wrong.push((
            "idle",
            Vec::new(),
            format!("moves at {usual:.1} m/s while it plays {}", animation.unwrap_or_default()),
        ));
    }
    let wrong = wrong.into_iter();
    let wrong = wrong.map(|(rule, with, why)| Break { thing: own, rule, with, why, mend: None });
    Some(Followed { own, line, wrong: wrong.collect(), speed: usual })
}

/// How deep the middle part of something is in another thing.
fn depth_in(
    space: &Space,
    [low, high]: [Vec3; 2],
    other: usize,
    thing: &Thing,
    moment: &Moment,
) -> Option<f32> {
    let mut most: Option<f32> = None;
    // A person is as deep as wide here: `size` also counts what the model does not fill.
    let side = thing.size.x.min(thing.size.z) * 0.3;
    for y in [-0.35, -0.2, 0.0, 0.2, 0.4] {
        for (x, z) in [(0.0, 0.0), (-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
            let point =
                moment.place + moment.turn * Vec3::new(x * side, y * thing.size.y, z * side);
            if point.cmplt(low).any() || point.cmpgt(high).any() {
                continue;
            }
            let mut leaves = 0;
            let mut depth = f32::INFINITY;
            for way in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
                if let Some(hit) =
                    space.first(point, way, 50.0, |it| it == other).filter(|it| it.leaves)
                {
                    leaves += 1;
                    depth = depth.min(hit.distance);
                }
            }
            if leaves >= 4 {
                // Even a thin thing counts: what matters is that it is crossed.
                most = Some(most.unwrap_or(0.0).max(depth + 0.02));
            }
        }
    }
    most
}
