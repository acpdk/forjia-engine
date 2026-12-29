use std::collections::{BTreeMap, BTreeSet};

use glam::{Quat, Vec3};

use crate::contacts::Before;
use crate::motion::Walk;
use crate::rules::Break;
use crate::tell::{Held, Seen, held, line_of, look};
use crate::thing::Thing;

/// Things of a kind with the same mistake that are told one by one.
const APART: usize = 3;

/// A level at a moment, and what was seen of it.
pub struct Level {
    /// All of its things.
    pub things: Vec<Thing>,
    /// How each one moves.
    pub walks: Vec<Walk>,
    /// What was seen.
    pub seen: Seen,
}

/// What a change broke.
pub struct Alarm {
    /// One line for each thing, or for several with the same mistake.
    pub text: String,
    /// The things that the change broke, by their place in the new list.
    pub broken: Vec<usize>,
}

/// Which thing of before each one is, and whether it changed.
struct Change {
    was: Vec<Option<usize>>,
    is_changed: Vec<bool>,
    removed: BTreeSet<usize>,
}

impl Change {
    fn new(old: &Level, things: &[Thing], walks: &[Walk]) -> Self {
        let ids: BTreeMap<&str, usize> =
            old.things.iter().enumerate().map(|(index, it)| (it.id.as_str(), index)).collect();
        fn by_id(walks: &[Walk]) -> BTreeMap<&str, &Walk> {
            walks.iter().map(|it| (it.id.as_str(), it)).collect()
        }
        let (before, now) = (by_id(&old.walks), by_id(walks));
        let is_same_walk = |id: &str| match (before.get(id), now.get(id)) {
            (Some(a), Some(b)) => {
                a.moments.len() == b.moments.len()
                    && a.moments.iter().zip(&b.moments).all(|(a, b)| {
                        a.place.distance(b.place) < 0.0005 && a.turn.angle_between(b.turn) < 0.001
                    })
            }
            (None, None) => true,
            _ => false,
        };
        let is_same = |a: &Thing, b: &Thing| {
            a.place.distance(b.place) < 0.0005
                && a.turn.angle_between(b.turn) < 0.001
                && a.size.distance(b.size) < 0.0005
                && a.model == b.model
                && a.traits == b.traits
                && is_same_walk(&a.id)
        };
        let was: Vec<Option<usize>> =
            things.iter().map(|it| ids.get(it.id.as_str()).copied()).collect();
        let is_changed = things
            .iter()
            .zip(&was)
            .map(|(it, was)| was.is_none_or(|was| !is_same(&old.things[was], it)))
            .collect();
        let left: BTreeSet<usize> = was.iter().flatten().copied().collect();
        let removed = (0..old.things.len()).filter(|it| !left.contains(it)).collect();
        Self { was, is_changed, removed }
    }

    fn unchanged(&self) -> Vec<Option<usize>> {
        self.was.iter().zip(&self.is_changed).map(|(was, is)| was.filter(|_| !*is)).collect()
    }
}

/// Looks at a level after a change and tells only what the change broke.
pub fn see_change(
    old: &Level,
    things: Vec<Thing>,
    walks: Vec<Walk>,
    seconds: f32,
) -> (Level, Alarm) {
    let change = Change::new(old, &things, &walks);
    let was = change.unchanged();
    let before = Before { raw: &old.seen.raw, was: &was };
    let seen = look(&things, &walks, seconds, &old.seen.known, Some(&before));
    let new = Level { things, walks, seen };
    let alarm = tell(old, &new, &change);
    (new, alarm)
}

fn tell(old: &Level, new: &Level, change: &Change) -> Alarm {
    // The things that a rule names count only where it is about a pair.
    let key = |level: &Level, it: &Break| {
        let is_pair = matches!(it.rule, "into" | "flush" | "twin" | "hidden" | "through");
        let with: Vec<String> =
            it.with.iter().filter(|_| is_pair).map(|it| level.things[*it].id.clone()).collect();
        (level.things[it.thing].id.clone(), it.rule, with)
    };
    let mut known: BTreeMap<_, Vec<&str>> = BTreeMap::new();
    for it in &old.seen.found {
        known.entry(key(old, it)).or_default().push(&it.why);
    }
    // What was changed near each thing: what it touched or touches, or had its place beside it.
    let mut near: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); new.things.len()];
    let mut has_lost = vec![false; new.things.len()];
    let mut lacks = vec![false; new.things.len()];
    let mut now: Vec<Option<usize>> = vec![None; old.things.len()];
    for (index, was) in change.was.iter().enumerate() {
        if let Some(was) = was {
            now[*was] = Some(index);
        }
    }
    for (index, was) in change.was.iter().enumerate() {
        let Some(was) = was else { continue };
        for other in &old.seen.contacts[*was].touches {
            match now[*other] {
                Some(it) => _ = near[index].insert(it),
                None => has_lost[index] = true,
            }
        }
    }
    // Who removes several things that touch each other means it. A single one may be forgotten.
    let is_alone =
        |it: &&usize| !old.seen.contacts[**it].touches.iter().any(|it| change.removed.contains(it));
    for it in change.removed.iter().filter(is_alone) {
        if let Some(beside) = old.seen.beside.get(it).and_then(|it| now[*it]) {
            lacks[beside] = true;
        }
    }
    let is_meant = together(old, new, change);
    let is_regular = |rule: &str| {
        !matches!(
            rule,
            "held" | "height" | "balance" | "into" | "flush" | "twin" | "hidden" | "through"
        )
    };
    // What is said of a thing without the numbers of the names.
    let plain = |level: &Level, it: &Break| {
        let why: String = it
            .why
            .split_inclusive(' ')
            .map(|word| {
                let is_name = word.contains('_');
                if is_name {
                    word.trim_end().trim_end_matches(|it: char| it.is_ascii_digit())
                } else {
                    word
                }
            })
            .collect();
        (level.things[it.thing].kind().to_string(), why)
    };
    let usual: BTreeSet<(String, String)> =
        old.seen.found.iter().map(|it| plain(old, it)).collect();
    let mut told: Vec<Break> = Vec::new();
    let mut around: Vec<(Break, Vec<usize>)> = Vec::new();
    for it in &new.seen.found {
        let before = known.get(&key(new, it));
        let is_own = change.is_changed[it.thing];
        // A thing that was changed and is still wrong in another way is told again.
        if before.is_some_and(|before| !is_own || before.contains(&it.why.as_str())) {
            continue;
        }
        // The same exception as another one of its kind has.
        if change.was[it.thing].is_none() && usual.contains(&plain(new, it)) {
            continue;
        }
        if is_regular(it.rule) && is_meant[it.thing] {
            continue;
        }
        if is_own {
            told.push(it.clone());
            continue;
        }
        let others = it.with.iter().chain(&near[it.thing]).copied();
        let others: Vec<usize> = others
            .filter(|other| change.is_changed[*other])
            .filter(|other| !(is_regular(it.rule) && is_meant[*other]))
            .collect();
        let is_about_lost = match it.rule {
            "gap" => false,
            "count" | "alone" => lacks[it.thing],
            _ => has_lost[it.thing],
        };
        if !others.is_empty() || is_about_lost {
            around.push((it.clone(), others));
        }
    }
    lost(old, new, change, &now, &mut told, &mut around);
    for (index, speed) in &new.seen.speeds {
        let Some(was) = change.was[*index] else { continue };
        let animation = |it: &Thing| it.traits.iter().find(|it| it.0 == "animation").cloned();
        let steps = animation(&new.things[*index]);
        let Some(before) = old.seen.speeds.get(&was).filter(|_| steps.is_some()) else { continue };
        let is_same = steps == animation(&old.things[was]);
        let is_other = *speed > before * 1.5 || *speed < before / 1.5;
        if is_same && is_other && !told.iter().any(|it| it.thing == *index && it.rule == "speed") {
            told.push(Break {
                thing: *index,
                rule: "speed",
                with: Vec::new(),
                why: format!("goes at {speed:.2} m/s with the steps that it had at {before:.2}"),
                mend: None,
            });
        }
    }
    let own: BTreeSet<usize> = told.iter().map(|it| it.thing).collect();
    // What is only a consequence of a change that is told already says nothing new, unless it lost
    // what held it.
    let is_new = |(it, others): &(Break, Vec<usize>)| {
        matches!(it.rule, "held" | "balance")
            || others.is_empty()
            || !others.iter().any(|it| own.contains(it))
    };
    told.extend(around.into_iter().filter(is_new).map(|it| it.0));
    write(new, told)
}

/// The things that a change took elsewhere or turned as one piece with others: who does that means it,
/// and a rule about where they are says nothing then. A small move of all of them may be a mistake.
fn together(old: &Level, new: &Level, change: &Change) -> Vec<bool> {
    let moves: Vec<Option<(Quat, Vec3)>> = new
        .things
        .iter()
        .enumerate()
        .map(|(index, thing)| {
            let was = &old.things[change.was[index].filter(|_| change.is_changed[index])?];
            let turn = thing.turn * was.turn.inverse();
            let is_far =
                turn.angle_between(Quat::IDENTITY) > 0.25 || was.place.distance(thing.place) > 0.35;
            (is_far && was.size == thing.size).then(|| (turn, thing.place - turn * was.place))
        })
        .collect();
    let is_with = |one: usize| {
        let Some((turn, by)) = moves[one] else { return false };
        moves.iter().enumerate().any(|(index, it)| {
            index != one
                && it.is_some_and(|it| turn.angle_between(it.0) < 0.004 && by.distance(it.1) < 0.03)
        })
    };
    (0..moves.len()).map(is_with).collect()
}

/// Things that something held and nothing holds now.
fn lost(
    old: &Level,
    new: &Level,
    change: &Change,
    now: &[Option<usize>],
    told: &mut Vec<Break>,
    around: &mut Vec<(Break, Vec<usize>)>,
) {
    let bulk = |it: &Thing| it.size.x * it.size.y * it.size.z;
    for (index, thing) in new.things.iter().enumerate() {
        let Some(was) = change.was[index] else { continue };
        if thing.moves || thing.triangles.is_empty() || old.things[was].moves {
            continue;
        }
        let (before, after) = (&old.seen.contacts[was], &new.seen.contacts[index]);
        let (stood, stands) = (held(before), held(after));
        let is_same = |it: &usize| now[*it].is_some_and(|it| !change.is_changed[it]);
        if !change.is_changed[index] && before.touches.iter().all(is_same) {
            continue;
        }
        if stood == Held::Floats || stands == Held::Stands {
            continue;
        }
        let kinds: BTreeSet<&str> = after.touches.iter().map(|it| new.things[*it].kind()).collect();
        let gone: Vec<usize> = before
            .touches
            .iter()
            .copied()
            .filter(|it| now[*it].is_none_or(|it| !after.touches.contains(&it)))
            // The small one of the two is held by the large one.
            .filter(|it| {
                bulk(&old.things[*it]) > bulk(thing)
                    || before.under.is_some_and(|under| under.0 == *it)
            })
            .filter(|it| !kinds.contains(old.things[*it].kind()))
            .collect();
        let is_worse = stood != stands || !gone.is_empty();
        let has_reason =
            |it: &Break| it.thing == index && matches!(it.rule, "held" | "place" | "height");
        let fell = stood == Held::Stands && !after.touches.is_empty();
        if !is_worse || (gone.is_empty() && !fell) {
            continue;
        }
        if told.iter().any(has_reason) || around.iter().any(|it| has_reason(&it.0)) {
            continue;
        }
        let names: Vec<&str> = gone.iter().map(|it| old.things[*it].id.as_str()).collect();
        let left = after.touches.iter().take(2).map(|it| new.things[*it].id.as_str());
        let left: Vec<&str> = left.collect();
        let left = if left.is_empty() {
            ", and touches nothing now".to_string()
        } else {
            format!(", and only {} now", left.join(" and "))
        };
        let why = if gone.is_empty() {
            format!(
                "stood on {} before the change, and now it is only beside or in it",
                before.under.map_or("something", |it| old.things[it.0].id.as_str())
            )
        } else {
            format!("touched {} before the change{left}", names.join(" and "))
        };
        let found = Break { thing: index, rule: "held", with: Vec::new(), why, mend: None };
        if change.is_changed[index] {
            told.push(found);
        } else {
            around.push((found, Vec::new()));
        }
    }
}

fn write(new: &Level, told: Vec<Break>) -> Alarm {
    let mut by_thing: BTreeMap<usize, Vec<Break>> = BTreeMap::new();
    for it in told {
        by_thing.entry(it.thing).or_default().push(it);
    }
    let broken: Vec<usize> = by_thing.keys().copied().collect();
    let mut alike: BTreeMap<(&str, &'static str), Vec<usize>> = BTreeMap::new();
    for (thing, found) in &by_thing {
        alike.entry((new.things[*thing].kind(), found[0].rule)).or_default().push(*thing);
    }
    let mut lines = Vec::new();
    for things in alike.values() {
        let shown = if things.len() > APART + 1 { APART } else { things.len() };
        for it in &things[..shown] {
            lines.push(line_of(&new.things[*it], by_thing[it].iter()));
        }
        let more: Vec<&str> =
            things[shown..].iter().map(|it| new.things[*it].id.as_str()).collect();
        if !more.is_empty() {
            lines.push(format!("the same for {} more: {}", more.len(), more.join(", ")));
        }
    }
    Alarm { text: lines.join("\n"), broken }
}
