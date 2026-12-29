use std::collections::{BTreeMap, BTreeSet};

use glam::{EulerRot, Quat, Vec3};

use crate::thing::Thing;

/// Places nearer than this are the same place of a rule.
const SAME: f32 = 0.015;
/// Turns nearer than this are the same, in degrees.
const SAME_TURN: f32 = 2.0;
/// Farther than this from its place, a thing is not in a wrong place but in another one.
const ASTRAY: f32 = 0.7;
/// Things of another kind that are looked at from each one.
const NEAR: usize = 3;
/// What share of a kind follows a rule.
const MOST: f32 = 0.6;

/// What breaks a rule.
#[derive(Clone, Debug)]
pub(crate) struct Break {
    pub(crate) thing: usize,
    /// Which rule it breaks. It stays the same when the numbers of the level change a little.
    pub(crate) rule: &'static str,
    /// The other things that the rule is about.
    pub(crate) with: Vec<usize>,
    pub(crate) why: String,
    pub(crate) mend: Option<String>,
}

/// The rules of a level and what breaks them.
#[derive(Default)]
pub(crate) struct Rules {
    /// What each kind does, in words.
    pub(crate) told: BTreeMap<String, Vec<String>>,
    pub(crate) breaks: Vec<Break>,
    /// Beside which thing each one has its place.
    pub(crate) beside: BTreeMap<usize, usize>,
    pub(crate) known: Known,
}

/// Rules that held before a change. After it they need fewer things that follow them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Known {
    /// The step of the rows of a kind.
    steps: BTreeMap<String, Vec3>,
    /// The places of a kind beside another one.
    slots: BTreeMap<(String, String), Vec<Vec3>>,
    /// Kinds whose things all had their place beside another kind.
    all_beside: BTreeSet<(String, String)>,
    /// What was the same in all of a kind.
    same: BTreeSet<(String, &'static str)>,
}

impl Known {
    /// Whether `count` of `all` is a rule. Fewer are enough for what was one before.
    fn is_rule(&self, kind: &str, name: &'static str, count: usize, all: usize) -> bool {
        (count >= 3 && count as f32 >= MOST * all as f32)
            || (count >= 2 && count * 2 > all && self.same.contains(&(kind.into(), name)))
    }
}

pub(crate) type Kinds<'a> = BTreeMap<&'a str, Vec<usize>>;

pub(crate) fn kinds_of(things: &[Thing]) -> Kinds<'_> {
    let mut kinds = Kinds::new();
    for (index, thing) in things.iter().enumerate() {
        kinds.entry(thing.kind()).or_default().push(index);
    }
    kinds
}

pub(crate) fn metres(value: Vec3) -> String {
    let round = |it: f32| (it * 1000.0).round() / 1000.0 + 0.0;
    format!("[{}, {}, {}]", round(value.x), round(value.y), round(value.z))
}

fn degrees(turn: Quat) -> String {
    let half = std::f32::consts::PI;
    let (mut x, mut y, mut z) = turn.to_euler(EulerRot::XYZEx);
    // The same turn, written as a turn around y alone.
    if (x.abs() - half).abs() < 0.001 && (z.abs() - half).abs() < 0.001 {
        (x, y, z) = (0.0, half - y, 0.0);
    }
    let round = |it: f32| (it.to_degrees() * 10.0).round() / 10.0 + 0.0;
    format!("[{}, {}, {}]", round(x), round(y), round(z))
}

/// The way that is told of a small move: its longest side first.
pub(crate) fn way(by: Vec3) -> String {
    let mut sides = [("x", by.x), ("y", by.y), ("z", by.z)];
    sides.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    let told: Vec<String> = sides
        .iter()
        .filter(|it| it.1.abs() >= 0.005 && it.1.abs() > sides[0].1.abs() * 0.1)
        .map(|(name, by)| format!("{by:+.2} in {name}"))
        .collect();
    if told.is_empty() { "a few millimetres".into() } else { told.join(", ") }
}

/// A place beside the things of another kind.
struct Slot {
    place: Vec3,
    /// Who is there: the thing and beside which one.
    taken: Vec<(usize, usize)>,
}

struct Beside {
    slots: Vec<Slot>,
    alone: Vec<usize>,
    cost: f32,
}

pub(crate) fn find(things: &[Thing], known: &Known) -> Rules {
    let kinds = kinds_of(things);
    let mut rules = Rules::default();
    let mut turned = vec![false; things.len()];
    let mut moved: Vec<Shift> = Vec::new();
    for (kind, members) in &kinds {
        let still: Vec<usize> = members.iter().copied().filter(|it| !things[*it].moves).collect();
        twins(things, &still, &mut rules);
        traits(things, kind, members, known, &mut rules);
        if still.len() < 3 {
            continue;
        }
        let best = kinds
            .iter()
            .filter(|(other, _)| *other != kind)
            .filter_map(|(other, theirs)| {
                let theirs: Vec<usize> =
                    theirs.iter().copied().filter(|it| !things[*it].moves).collect();
                let slots = known.slots.get(&((*kind).to_string(), (*other).to_string()));
                Some((*other, beside(things, &still, &theirs, slots)?, theirs))
            })
            .min_by(|a, b| a.1.cost.total_cmp(&b.1.cost));
        if let Some((other, found, theirs)) = best {
            let places = found.slots.iter().map(|it| it.place).collect();
            rules.known.slots.insert(((*kind).to_string(), other.to_string()), places);
            let pair = ((*kind).to_string(), other.to_string());
            let was_all = known.all_beside.contains(&pair);
            if found.alone.is_empty() || was_all {
                rules.known.all_beside.insert(pair);
            }
            tell_beside(
                things,
                kind,
                other,
                &found,
                &still,
                &theirs,
                &mut rules,
                &mut moved,
                &mut turned,
                was_all,
            );
        }
        row(things, kind, &still, known.steps.get(*kind), &mut rules, &mut moved);
        chain(things, kind, &still, known, &mut rules);
        facing(things, kind, &still, &kinds, &turned, known, &mut rules);
    }
    blame(things, moved, &mut rules);
    rules
}

/// A thing that is not in its place beside another one.
struct Shift {
    thing: usize,
    beside: Option<usize>,
    by: Vec3,
    why: String,
}

fn beside(
    things: &[Thing],
    own: &[usize],
    theirs: &[usize],
    known: Option<&Vec<Vec3>>,
) -> Option<Beside> {
    if theirs.len() < 2 {
        return None;
    }
    let mut pairs: Vec<(usize, usize, Vec3)> = Vec::new();
    for a in own {
        let mut near: Vec<(f32, usize)> =
            theirs.iter().map(|b| (things[*a].place.distance(things[*b].place), *b)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, b) in near.into_iter().take(NEAR).filter(|it| it.0 < 5.0) {
            let (it, other) = (&things[*a], &things[b]);
            pairs.push((*a, b, other.turn.inverse() * (it.place - other.place)));
        }
    }
    let mut left: Vec<usize> = own.to_vec();
    let mut slots: Vec<Slot> = Vec::new();
    let is_enough =
        |count: usize| count >= 3 || (count == 2 && (theirs.len() == 2 || own.len() <= 8));
    let mut known = known.into_iter().flatten();
    loop {
        let open: Vec<&(usize, usize, Vec3)> =
            pairs.iter().filter(|it| left.contains(&it.0)).collect();
        let at = |place: Vec3| -> Vec<(usize, usize)> {
            let mut found: Vec<(usize, usize)> = Vec::new();
            for (a, b, _) in open.iter().filter(|it| it.2.distance(place) < SAME) {
                if !found.iter().any(|it| it.0 == *a) {
                    found.push((*a, *b));
                }
            }
            found
        };
        let best = open.iter().map(|it| (it.2, at(it.2))).max_by_key(|it| {
            // Among equal ones, the nearest.
            (it.1.len(), -(it.0.length() * 1000.0) as i64)
        });
        // A place of before is one with a single thing in it too.
        let before = known.by_ref().map(|it| (*it, at(*it))).find(|it| !it.1.is_empty());
        let best = before.or_else(|| best.filter(|it| is_enough(it.1.len())));
        let Some((place, taken)) = best else { break };
        left.retain(|it| !taken.iter().any(|taken| taken.0 == *it));
        slots.push(Slot { place, taken });
    }
    let explained = own.len() - left.len();
    let mean = slots.iter().map(|it| it.place.length()).sum::<f32>() / slots.len().max(1) as f32;
    // A small thing has its place beside a large one, not the other way round.
    let size = |it: usize| things[it].size.max_element();
    let is_small = if size(theirs[0]) < size(own[0]) { 1.5 } else { 0.0 };
    let cost = slots.len() as f32 + 3.0 * left.len() as f32 + mean * 0.5 + is_small;
    let tells = explained as f32 >= MOST * own.len() as f32 && slots.len() * 5 <= own.len() * 3;
    (tells && !slots.is_empty()).then_some(Beside { slots, alone: left, cost })
}

#[allow(clippy::too_many_arguments)]
fn tell_beside(
    things: &[Thing],
    kind: &str,
    other: &str,
    found: &Beside,
    own: &[usize],
    theirs: &[usize],
    rules: &mut Rules,
    moved: &mut Vec<Shift>,
    turned: &mut [bool],
    was_all: bool,
) {
    let places: Vec<String> = found.slots.iter().take(6).map(|it| metres(it.place)).collect();
    let more = if found.slots.len() > 6 { ", ..." } else { "" };
    let share = if found.alone.is_empty() {
        "all".to_string()
    } else {
        let count: usize = found.slots.iter().map(|it| it.taken.len()).sum();
        format!("{count}")
    };
    let line =
        format!("{share} beside a {other}, at {}{more} from its centre", places.join(" or "));
    rules.told.entry(kind.into()).or_default().push(line);

    let mut taken: Vec<(usize, usize)> = Vec::new();
    for (index, slot) in found.slots.iter().enumerate() {
        for (a, b) in &slot.taken {
            rules.beside.insert(*a, *b);
            taken.push((index, *b));
        }
        let turn = |(a, b): &(usize, usize)| things[*b].turn.inverse() * things[*a].turn;
        // All of a kind look the same after the same turns.
        let sample = &things[slot.taken[0].0];
        let angle = |a: Quat, b: Quat| sample.apart(a, b);
        let same =
            |it: Quat| slot.taken.iter().filter(|other| angle(turn(other), it) < SAME_TURN).count();
        let Some(usual) = slot.taken.iter().map(turn).max_by_key(|it| same(*it)) else { continue };
        if same(usual) < 3 || (same(usual) as f32) < MOST * slot.taken.len() as f32 {
            continue;
        }
        for pair in &slot.taken {
            turned[pair.0] = true;
            let off = angle(turn(pair), usual);
            if off >= SAME_TURN {
                let kin = things
                    [slot.taken.iter().find(|it| angle(turn(it), usual) < 1.0).unwrap_or(pair).0]
                    .id
                    .clone();
                rules.breaks.push(Break {
                    thing: pair.0,
                    rule: "turn",
                    with: vec![pair.1],
                    why: format!("is turned {off:.0} degrees from how {kin} and {} more are beside their {other}", same(usual) - 1),
                    mend: Some(format!("rotation {}", degrees(things[pair.1].turn * usual))),
                });
            }
        }
    }
    let mut late: Vec<usize> = Vec::new();
    for a in &found.alone {
        let free = theirs.iter().flat_map(|b| {
            found.slots.iter().enumerate().map(move |(index, slot)| (index, *b, slot.place))
        });
        let free = free.filter(|(index, b, _)| !taken.contains(&(*index, *b)));
        let place = |b: usize, place: Vec3| things[b].place + things[b].turn * place;
        let nearest = free.map(|(index, b, slot)| (index, b, things[*a].place - place(b, slot)));
        let nearest = nearest.min_by(|x, y| x.2.length().total_cmp(&y.2.length()));
        match nearest.filter(|it| it.2.length() < ASTRAY) {
            Some((index, b, by)) => {
                taken.push((index, b));
                rules.beside.insert(*a, b);
                let kin = found.slots[index].taken.len();
                let id = &things[b].id;
                moved.push(Shift {
                    thing: *a,
                    beside: Some(b),
                    by,
                    why: format!(
                        "is {} from its place beside {id}, which {kin} others keep",
                        way(by)
                    ),
                });
            }
            None => late.push(*a),
        }
    }
    // What only stands at the same distance from another thing can go elsewhere without it.
    let is_near = |(a, b): &(usize, usize)| {
        let ([low, high], [from, to]) = (things[*a].bounds(), things[*b].bounds());
        (low - 0.05).cmple(to).all() && (from - 0.05).cmple(high).all()
    };
    let mut pairs = found.slots.iter().flat_map(|it| &it.taken);
    let is_part = pairs.any(is_near);
    for a in late.into_iter().filter(|_| was_all && is_part) {
        rules.breaks.push(Break {
            thing: a,
            rule: "alone",
            with: Vec::new(),
            why: format!("has no {other} beside it, and the {} others do", own.len() - 1),
            mend: None,
        });
    }
    // Who has fewer than the others.
    let count = |b: usize| taken.iter().filter(|it| it.1 == b).count();
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    theirs.iter().for_each(|b| *counts.entry(count(*b)).or_default() += 1);
    let Some((usual, many)) = counts.into_iter().max_by_key(|it| it.1) else { return };
    if !is_part || usual == 0 || many < 3 || (many as f32) < MOST * theirs.len() as f32 {
        return;
    }
    let alike = |n: usize| theirs.iter().filter(|b| count(**b) == n).count();
    // Several with as few are the ends of a row or another variety.
    for b in theirs
        .iter()
        .filter(|b| count(**b) < usual && alike(count(**b)) < if count(**b) == 0 { 2 } else { 3 })
    {
        let is_common =
            |it: &&(usize, &Slot)| it.1.taken.len() as f32 >= MOST * theirs.len() as f32;
        let slots: Vec<(usize, &Slot)> = found.slots.iter().enumerate().collect();
        let free = slots.iter().filter(is_common).filter(|it| !taken.contains(&(it.0, *b)));
        let free: Vec<String> =
            free.map(|it| metres(things[*b].place + things[*b].turn * it.1.place)).collect();
        let mend = (!free.is_empty()).then(|| format!("add a {kind} at {}", free.join(" and ")));
        rules.breaks.push(Break {
            thing: *b,
            rule: "count",
            with: theirs_near(things, *b, own),
            why: format!("has {} {kind} beside it and the others {usual}", count(*b)),
            mend,
        });
    }
}

fn theirs_near(things: &[Thing], own: usize, theirs: &[usize]) -> Vec<usize> {
    let far = |it: &usize| things[*it].place.distance(things[own].place);
    theirs.iter().copied().filter(|it| far(it) < 5.0).collect()
}

/// Moves of several things that are explained by one: the one that they are beside.
fn blame(things: &[Thing], moved: Vec<Shift>, rules: &mut Rules) {
    let moved = without_chance(things, moved);
    let mut done = vec![false; moved.len()];
    for index in 0..moved.len() {
        let Some(b) = moved[index].beside.filter(|_| !done[index]) else { continue };
        let alike: Vec<usize> = (0..moved.len())
            .filter(|it| {
                moved[*it].beside == Some(b) && moved[*it].by.distance(moved[index].by) < 0.02
            })
            .collect();
        let all = rules.beside.values().filter(|it| **it == b).count();
        if alike.len() >= 2 && alike.len() * 2 > all {
            let by = -moved[index].by;
            let names: Vec<&str> =
                alike.iter().map(|it| things[moved[*it].thing].id.as_str()).collect();
            rules.breaks.push(Break {
                thing: b,
                rule: "place",
                with: alike.iter().map(|it| moved[*it].thing).collect(),
                why: format!(
                    "is {} from its place: {} are where it should have them",
                    way(by),
                    names.join(", ")
                ),
                mend: Some(format!("position {}", metres(things[b].place - by))),
            });
            alike.iter().for_each(|it| done[*it] = true);
        }
    }
    for (shift, _) in moved.iter().zip(&done).filter(|it| !*it.1) {
        rules.breaks.push(Break {
            thing: shift.thing,
            rule: "place",
            with: shift.beside.into_iter().collect(),
            why: shift.why.clone(),
            mend: Some(format!("position {}", metres(things[shift.thing].place - shift.by))),
        });
    }
}

/// When many of a kind are a little out of place, it is by chance, and only what is much farther is told.
fn without_chance(things: &[Thing], moved: Vec<Shift>) -> Vec<Shift> {
    let mut by_kind: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for it in &moved {
        by_kind.entry(things[it.thing].kind().into()).or_default().push(it.by.length());
    }
    by_kind.values_mut().for_each(|it| it.sort_by(f32::total_cmp));
    let is_odd = |it: &Shift| {
        let all = &by_kind[things[it.thing].kind()];
        all.len() < 6 || it.by.length() > all[all.len() / 2] * 2.0
    };
    moved.into_iter().filter(|it| is_odd(it)).collect()
}

/// Two of a kind in one place.
fn twins(things: &[Thing], own: &[usize], rules: &mut Rules) {
    for (n, a) in own.iter().enumerate() {
        for b in &own[n + 1..] {
            let (one, two) = (&things[*a], &things[*b]);
            let near = one.size.min(two.size).min_element() * 0.3;
            if one.place.distance(two.place) < near.max(0.01) && one.size.distance(two.size) < 0.05
            {
                rules.breaks.push(Break {
                    thing: *b,
                    rule: "twin",
                    with: vec![*a],
                    why: format!("is in the same place as {}", one.id),
                    mend: Some("remove one of them".into()),
                });
            }
        }
    }
}

/// What nearly all of a kind have, or each one shares with its neighbours.
fn traits(things: &[Thing], kind: &str, own: &[usize], known: &Known, rules: &mut Rules) {
    let size = |it: &Thing| format!("{:.2} x {:.2} x {:.2}", it.size.x, it.size.y, it.size.z);
    let mut all: Vec<(&'static str, Vec<String>)> =
        vec![("size", own.iter().map(|it| size(&things[*it])).collect())];
    let names: BTreeSet<&'static str> =
        own.iter().flat_map(|it| things[*it].traits.iter().map(|it| it.0)).collect();
    for name in names {
        let of = |thing: &Thing| {
            let found = thing.traits.iter().find(|it| it.0 == name);
            found.map_or_else(|| "none".to_string(), |it| it.1.clone())
        };
        all.push((name, own.iter().map(|it| of(&things[*it])).collect()));
    }
    let mut same = Vec::new();
    for (name, values) in all {
        let count = |value: &String| values.iter().filter(|it| *it == value).count();
        let Some(usual) = values.iter().max_by_key(|it| count(it)) else { continue };
        let many = count(usual);
        if many == own.len() {
            same.push(format!("{name} {usual}"));
            rules.known.same.insert((kind.into(), name));
            continue;
        }
        if known.is_rule(kind, name, many, own.len()) {
            same.push(format!("{name} {usual} ({many} of {})", own.len()));
            // Three of the same are another variety, not a mistake.
            for (value, thing) in
                values.iter().zip(own).filter(|it| it.0 != usual && count(it.0) < 3)
            {
                rules.breaks.push(Break {
                    thing: *thing,
                    rule: name,
                    with: Vec::new(),
                    why: format!("has {name} {value} and {many} others {usual}"),
                    mend: Some(format!("{name} {usual}")),
                });
            }
            continue;
        }
        let distinct: BTreeSet<&String> = values.iter().collect();
        if name == "size" {
            odd_size(things, own, rules);
        }
        if distinct.len() > 6 || own.len() < 6 {
            same.push(format!("{name} varies"));
            continue;
        }
        same.push(format!(
            "{name} is one of {}",
            distinct.into_iter().cloned().collect::<Vec<_>>().join(" or ")
        ));
        let near = |n: usize| {
            let far = |it: &usize| things[own[*it]].place.distance(things[own[n]].place);
            let mut others: Vec<usize> = (0..own.len()).filter(|it| *it != n).collect();
            others.sort_by(|a, b| far(a).total_cmp(&far(b)));
            [others[0], others[1]]
        };
        let fits: Vec<bool> =
            (0..own.len()).map(|n| near(n).iter().any(|it| values[*it] == values[n])).collect();
        let lone = fits.iter().filter(|it| !**it).count();
        if lone * 8 <= own.len() {
            for n in (0..own.len()).filter(|it| !fits[*it]) {
                let [a, b] = near(n);
                if values[a] == values[b] {
                    rules.breaks.push(Break {
                        thing: own[n],
                        rule: name,
                        with: vec![own[a], own[b]],
                        why: format!(
                            "has {name} {} and its neighbours, such as {}, {}",
                            values[n], things[own[a]].id, values[a]
                        ),
                        mend: Some(format!("{name} {}", values[a])),
                    });
                }
            }
        }
    }
    rules.told.entry(kind.into()).or_default().push(same.join("; "));
}

fn odd_size(things: &[Thing], own: &[usize], rules: &mut Rules) {
    if own.len() < 4 {
        return;
    }
    for a in own {
        let others = own.iter().filter(|it| *it != a).map(|it| things[*it].size.max_element());
        let (low, high) =
            others.fold((f32::INFINITY, 0.0_f32), |(a, b), it| (a.min(it), b.max(it)));
        let size = things[*a].size.max_element();
        if size > high * 1.4 || size < low / 1.4 {
            rules.breaks.push(Break {
                thing: *a,
                rule: "size",
                with: Vec::new(),
                why: format!(
                    "measures {size:.2} at most and the others between {low:.2} and {high:.2}"
                ),
                mend: None,
            });
        }
    }
}

/// Things at equal steps.
fn row(
    things: &[Thing],
    kind: &str,
    own: &[usize],
    known: Option<&Vec3>,
    rules: &mut Rules,
    moved: &mut Vec<Shift>,
) {
    if own.len() < 5 {
        return;
    }
    let place = |it: usize| things[it].place;
    let mut steps: Vec<Vec3> = Vec::new();
    for a in own {
        let mut near: Vec<Vec3> =
            own.iter().filter(|it| *it != a).map(|it| place(*it) - place(*a)).collect();
        near.sort_by(|a, b| a.length().total_cmp(&b.length()));
        let is_ahead = |it: &Vec3| {
            it.x > 0.01
                || (it.x.abs() <= 0.01 && (it.z > 0.01 || (it.z.abs() <= 0.01 && it.y > 0.0)))
        };
        steps.extend(near.into_iter().take(8).filter(|it| it.length() > 0.05 && is_ahead(it)));
    }
    let at =
        |spot: Vec3, room: f32| own.iter().copied().find(|it| place(*it).distance(spot) < room);
    let votes = |step: Vec3| steps.iter().filter(|it| it.distance(step) < SAME).count();
    let best = steps.iter().copied().max_by_key(|it| (votes(*it), -(it.length() * 1000.0) as i64));
    let best = best.filter(|it| votes(*it) * 2 >= own.len() && votes(*it) >= 4);
    let Some(step) = best.or(known.copied().filter(|it| votes(*it) >= 2)) else { return };
    rules.known.steps.insert(kind.into(), step);
    rules
        .told
        .entry(kind.into())
        .or_default()
        .push(format!("in rows with a step of {}", metres(step)));
    let is_in_row =
        |it: usize| at(place(it) + step, SAME).is_some() || at(place(it) - step, SAME).is_some();
    let room = (step.length() * 0.45).min(ASTRAY);
    for a in own {
        for side in [step, -step] {
            let spot = place(*a) + side;
            if at(spot, SAME).is_some() || !is_in_row(*a) {
                continue;
            }
            let goes_on = at(spot + side, SAME).is_some();
            let near = own.iter().copied().filter(|it| place(*it).distance(spot) < room);
            match near.min_by(|a, b| place(*a).distance(spot).total_cmp(&place(*b).distance(spot)))
            {
                Some(near) if !is_in_row(near) => {
                    if !moved.iter().any(|it| it.thing == near) {
                        let by = place(near) - spot;
                        moved.push(Shift {
                            thing: near,
                            beside: None,
                            by,
                            why: format!(
                                "is {} from its place in the row, one step from {}",
                                way(by),
                                things[*a].id
                            ),
                        });
                    }
                }
                None if goes_on && side == step => rules.breaks.push(Break {
                    thing: *a,
                    rule: "gap",
                    with: at(spot + side, SAME).into_iter().collect(),
                    why: format!("has no {kind} after it, and the row goes on after the gap"),
                    mend: Some(format!("add a {kind} at {}", metres(spot))),
                }),
                _ => {}
            }
        }
    }
}

/// Long things that go on from the end of one to the end of the next, such as the parts of a fence.
fn chain(things: &[Thing], kind: &str, own: &[usize], known: &Known, rules: &mut Rules) {
    let long = |it: usize| things[it].size.max_element();
    let mut sides: Vec<f32> = things[own[0]].size.to_array().into();
    sides.sort_by(f32::total_cmp);
    if own.len() < 4 || sides[2] < sides[1] * 1.5 {
        return;
    }
    let was = known.same.contains(&(kind.into(), "chain"));
    // For each end the nearest end of another one.
    let mut near: Vec<(usize, usize, f32)> = Vec::new();
    for a in own {
        for end in things[*a].ends() {
            let others = own.iter().filter(|it| *it != a);
            let far = others.flat_map(|b| things[*b].ends().map(|it| (*a, *b, it.distance(end))));
            near.extend(far.min_by(|a, b| a.2.total_cmp(&b.2)));
        }
    }
    let is_joined = |it: &&(usize, usize, f32)| it.2 < long(it.0) * 0.06;
    let mut gaps: Vec<f32> = near.iter().filter(is_joined).map(|it| it.2).collect();
    let joined: BTreeSet<usize> = near.iter().filter(is_joined).map(|it| it.0).collect();
    if (joined.len() as f32) < MOST * own.len() as f32 {
        return;
    }
    gaps.sort_by(f32::total_cmp);
    let most = gaps[(gaps.len() - 1) * 9 / 10];
    rules.known.same.insert((kind.into(), "chain"));
    rules
        .told
        .entry(kind.into())
        .or_default()
        .push(format!("in chains, with at most {most:.2} m from the end of one to the next"));
    let reach = if was { 0.75 } else { 0.4 };
    // Several with the same space between them are where one chain ends and the next begins.
    let alike = |gap: f32| near.iter().filter(|it| (it.2 - gap).abs() < 0.01).count();
    for (a, b, gap) in near.iter().copied() {
        if alike(gap) < 5 && gap > (most * 1.6).max(0.015) && gap < long(a) * reach {
            rules.breaks.push(Break {
                thing: a,
                rule: "chain",
                with: vec![b],
                why: format!(
                    "ends {gap:.2} m away from the end of {} and the others at most {most:.2}",
                    things[b].id
                ),
                mend: None,
            });
        }
    }
}

/// Where the things of a kind look: at one point, or to the same side.
fn facing(
    things: &[Thing],
    kind: &str,
    own: &[usize],
    kinds: &Kinds<'_>,
    turned: &[bool],
    known: &Known,
    rules: &mut Rules,
) {
    let sample = &things[own[0]];
    let gap = |a: f32, b: f32| sample.between(a, b);
    let varied =
        own.iter().any(|it| gap(things[*it].heading(), things[own[0]].heading()) > SAME_TURN);
    if !varied {
        rules.known.same.insert((kind.into(), "facing"));
        if things[own[0]].heading().abs() > SAME_TURN {
            rules
                .told
                .entry(kind.into())
                .or_default()
                .push(format!("all look to {:.0} degrees", things[own[0]].heading()));
        }
        return;
    }
    let toward = |it: usize, point: Vec3| {
        let way = point - things[it].place;
        (Vec3::new(way.x, 0.0, way.z).length() > 0.5).then(|| way.x.atan2(way.z).to_degrees())
    };
    let middle = own.iter().map(|it| things[*it].place).sum::<Vec3>() / own.len() as f32;
    let single = kinds.iter().filter(|it| it.1.len() == 1).map(|it| {
        (
            format!("{}, {}", things[it.1[0]].id, metres(things[it.1[0]].place)),
            things[it.1[0]].place,
        )
    });
    let points =
        std::iter::once((format!("their middle, {}", metres(middle)), middle)).chain(single);
    let fits = |point: Vec3, behind: f32| {
        own.iter()
            .filter(|it| {
                toward(**it, point)
                    .is_some_and(|to| gap(to + behind, things[**it].heading()) < SAME_TURN)
            })
            .count()
    };
    let best = points
        .flat_map(|(name, point)| [(name.clone(), point, 0.0), (name, point, 180.0)])
        .max_by_key(|it| fits(it.1, it.2));
    let is_rule = |count: usize| known.is_rule(kind, "facing", count, own.len());
    let mut say = |it: usize, right: f32, rule: &str| {
        let off = gap(right, things[it].heading());
        if off >= SAME_TURN && !turned[it] {
            rules.breaks.push(Break {
                thing: it,
                rule: "facing",
                with: Vec::new(),
                why: format!(
                    "looks to {:.0} degrees, {off:.0} away from {rule}",
                    things[it].heading()
                ),
                mend: Some(format!(
                    "rotation {}",
                    degrees(
                        Quat::from_rotation_y((right - things[it].heading()).to_radians())
                            * things[it].turn
                    )
                )),
            });
        }
    };
    let same =
        |to: f32| own.iter().filter(|it| gap(things[**it].heading(), to) < SAME_TURN).count();
    let usual =
        own.iter().map(|it| things[*it].heading()).max_by_key(|it| same(*it)).unwrap_or_default();
    if let Some((name, point, behind)) =
        best.filter(|it| is_rule(fits(it.1, it.2)) && fits(it.1, it.2) > same(usual))
    {
        let how = if behind > 0.0 { "with their back to" } else { "at" };
        for it in own {
            if let Some(to) = toward(*it, point) {
                say(*it, to + behind, "its rule");
            }
        }
        rules
            .told
            .entry(kind.into())
            .or_default()
            .push(format!("{} look {how} {name}", fits(point, behind)));
    } else if is_rule(same(usual)) {
        own.iter().for_each(|it| say(*it, usual, "the others"));
        rules
            .told
            .entry(kind.into())
            .or_default()
            .push(format!("{} look to {usual:.0} degrees", same(usual)));
    }
}
