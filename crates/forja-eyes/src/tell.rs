use std::collections::BTreeMap;

use crate::contacts::{Before, Contacts, TOUCH, contacts_of, shared};
use crate::motion::{Walk, tell as tell_motion};
use crate::rules::{Break, Kinds, Known, Rules, find, kinds_of, metres};
use crate::thing::Thing;

/// What an agent sees.
pub struct Seen {
    /// The level as rules, and what breaks them.
    pub text: String,
    /// What breaks a rule: the place in the list of things, and what is said of it.
    pub breaks: Vec<(usize, String)>,
    /// Beside which thing each one has its place.
    pub beside: BTreeMap<usize, usize>,
    pub(crate) found: Vec<Break>,
    pub(crate) known: Known,
    /// How fast each thing that moves goes.
    pub(crate) speeds: BTreeMap<usize, f32>,
    pub(crate) raw: Vec<Contacts>,
    pub(crate) contacts: Vec<Contacts>,
}

/// Looks at a level. `walks` are the things that move and `seconds` what a tick lasts.
pub fn see(things: &[Thing], walks: &[Walk], seconds: f32) -> Seen {
    look(things, walks, seconds, &Known::default(), None)
}

pub(crate) fn look(
    things: &[Thing],
    walks: &[Walk],
    seconds: f32,
    known: &Known,
    before: Option<&Before<'_>>,
) -> Seen {
    let kinds = kinds_of(things);
    let raw = contacts_of(things, before);
    let contacts = shared(&raw);
    let mut rules = find(things, known);
    touching(things, &kinds, &contacts, &mut rules.told, &mut rules.breaks);
    crossing(things, &contacts, &mut rules.breaks);
    let (moving, wrong, speeds) = tell_motion(things, walks, seconds);
    rules.breaks.extend(wrong);

    let mut breaks: BTreeMap<usize, Vec<&Break>> = BTreeMap::new();
    for found in &rules.breaks {
        breaks.entry(found.thing).or_default().push(found);
    }
    let breaks: Vec<(usize, String)> = breaks
        .into_iter()
        .map(|(thing, found)| {
            let line = line_of(&things[thing], found.into_iter());
            (thing, line)
        })
        .collect();
    let mut text = format!(
        "BREAKS A RULE ({}; after -> what would mend it; some may be on purpose)\n",
        breaks.len()
    );
    for (_, line) in &breaks {
        text += &format!("- {line}\n");
    }
    text += "\nTHE RULES (things of a kind share a name; `beside` is measured along the sides of the other thing)\n";
    for (kind, members) in &kinds {
        let first = &things[members[0]];
        let model = first.model.as_ref().map(|it| format!(" [{it}]")).unwrap_or_default();
        let at = if members.len() == 1 {
            format!(" at {}", metres(first.place))
        } else {
            format!(" x{}", members.len())
        };
        let told = rules.told.get(*kind).map(|it| it.join(". ")).unwrap_or_default();
        text += &format!("- {kind}{model}{at}: {told}\n");
    }
    if !moving.is_empty() {
        text += "\nWHAT MOVES\n";
        for line in moving {
            text += &format!("- {line}\n");
        }
    }
    let Rules { breaks: found, beside, known, .. } = rules;
    Seen { text, breaks, beside, found, known, speeds, raw, contacts }
}

/// What is said of a thing.
pub(crate) fn line_of<'a>(thing: &Thing, found: impl Iterator<Item = &'a Break>) -> String {
    let mut why: Vec<String> = Vec::new();
    for it in found {
        let mend = it.mend.as_ref().map(|it| format!(" -> {it}")).unwrap_or_default();
        let line = format!("{}{mend}", it.why);
        if !why.contains(&line) {
            why.push(line);
        }
    }
    format!("{}: {}", thing.id, why.join("; "))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Held {
    Stands,
    Touches,
    Floats,
}

pub(crate) fn held(it: &Contacts) -> Held {
    let touches = |gap: f32| gap < TOUCH;
    if it.under.is_some_and(|it| touches(it.1)) {
        Held::Stands
    } else if it.nearest.is_some_and(|it| touches(it.1)) || !it.into.is_empty() {
        Held::Touches
    } else {
        Held::Floats
    }
}

/// What holds each kind, and who is not held like its kin.
fn touching(
    things: &[Thing],
    kinds: &Kinds<'_>,
    contacts: &[Contacts],
    told: &mut BTreeMap<String, Vec<String>>,
    breaks: &mut Vec<Break>,
) {
    for (kind, members) in kinds {
        let drawn: Vec<usize> = members
            .iter()
            .copied()
            .filter(|it| !things[*it].moves && !things[*it].triangles.is_empty())
            .collect();
        if drawn.is_empty() {
            continue;
        }
        let count = |it: Held| drawn.iter().filter(|a| held(&contacts[**a]) == it).count();
        let usual =
            [Held::Stands, Held::Touches, Held::Floats].into_iter().max_by_key(|it| count(*it));
        let Some(usual) = usual else { continue };
        let is_rule = drawn.len() >= 3 && count(usual) * 5 >= drawn.len() * 3;
        let name =
            |it: Option<(usize, f32)>| it.map_or("nothing", |it| things[it.0].kind()).to_string();
        let on = |held: Held, it: usize| match held {
            Held::Stands => format!("on {}", name(contacts[it].under)),
            Held::Touches => format!("held by {}", name(contacts[it].nearest)),
            Held::Floats => format!("in the air over {}", name(contacts[it].under)),
        };
        let mut how: BTreeMap<String, usize> = BTreeMap::new();
        drawn.iter().for_each(|it| *how.entry(on(held(&contacts[*it]), *it)).or_default() += 1);
        let mut how: Vec<(String, usize)> = how.into_iter().collect();
        how.sort_by_key(|it| std::cmp::Reverse(it.1));
        let how: Vec<String> = how
            .into_iter()
            .take(4)
            .map(|(it, n)| if drawn.len() == 1 { it } else { format!("{n} {it}") })
            .collect();
        let mut line = how.join(", ");
        let mut gaps: Vec<f32> =
            drawn.iter().filter_map(|it| contacts[*it].under).map(|it| it.1).collect();
        gaps.sort_by(f32::total_cmp);
        let middle = gaps.get(gaps.len() / 2).copied().unwrap_or_default();
        if usual == Held::Floats {
            line += &format!(", {middle:.2} m high");
        }
        told.entry((*kind).to_string()).or_default().push(line);
        let leaning = drawn.iter().filter(|it| contacts[**it].leans.is_some()).count();
        for a in drawn {
            let it = &contacts[a];
            let now = held(it);
            let below = it.under.map(|(b, gap)| (format!("{gap:.2} m over {}", things[b].id), gap));
            let drop =
                |gap: f32| format!("position {}", metres(things[a].place - glam::Vec3::Y * gap));
            let mut say =
                |rule: &'static str, with: Vec<usize>, why: String, mend: Option<String>| {
                    breaks.push(Break { thing: a, rule, with, why, mend });
                };
            let below_it: Vec<usize> = it.under.map(|it| it.0).into_iter().collect();
            if now == Held::Floats && !(is_rule && usual == Held::Floats) {
                let near = it
                    .nearest
                    .filter(|it| it.1 > 0.0)
                    .map(|(b, gap)| format!("the nearest thing is {} at {gap:.2} m", things[b].id));
                let under =
                    below.as_ref().map(|it| format!(", and it is {}", it.0)).unwrap_or_default();
                let mend = below.filter(|_| usual == Held::Stands).map(|it| drop(it.1));
                say(
                    "held",
                    below_it.clone(),
                    format!(
                        "touches nothing: {}{under}",
                        near.unwrap_or_else(|| "nothing is near".into())
                    ),
                    mend,
                );
            } else if is_rule && usual == Held::Floats {
                if let Some((_, gap)) = it.under.filter(|it| (it.1 - middle).abs() > 0.02) {
                    say(
                        "height",
                        below_it.clone(),
                        format!("is {gap:.2} m high and the others {middle:.2}"),
                        Some(drop(gap - middle)),
                    );
                }
            } else if is_rule && usual == Held::Stands && now == Held::Touches {
                let is_hung = it.over.is_some_and(|it| it.1.abs() < TOUCH);
                if let Some((text, gap)) = below.filter(|it| it.1 > TOUCH && !is_hung) {
                    say(
                        "held",
                        below_it.clone(),
                        format!("does not rest on what is under it: it is {text}"),
                        Some(drop(gap)),
                    );
                }
            }
            if let Some(over) = it.leans.filter(|_| leaning * 2 <= members.len() || leaning < 3) {
                say(
                    "balance",
                    below_it.clone(),
                    format!("would fall: its middle is {over:.2} m past the edge of what holds it"),
                    None,
                );
            }
            if let Some(b) = it.hidden_in {
                say(
                    "hidden",
                    vec![b],
                    format!("is all inside {}, so nobody sees it", things[b].id),
                    None,
                );
            }
        }
    }
}

/// Things that go into others, unless all of their kind do.
fn crossing(things: &[Thing], contacts: &[Contacts], breaks: &mut Vec<Break>) {
    type Pairs = Vec<(usize, usize, f32)>;
    let mut kinds: BTreeMap<(&str, &str), Pairs> = BTreeMap::new();
    for (a, it) in contacts.iter().enumerate().filter(|it| !things[it.0].moves) {
        for (b, depth) in it.into.iter().filter(|it| !things[it.0].moves) {
            kinds.entry((things[a].kind(), things[*b].kind())).or_default().push((a, *b, *depth));
        }
    }
    let of_kind = |kind: &str| things.iter().filter(|it| it.kind() == kind).count();
    let mut told: Vec<(usize, usize)> = Vec::new();
    for ((one, two), pairs) in kinds {
        let mut depths: Vec<f32> = pairs.iter().map(|it| it.2).collect();
        depths.sort_by(f32::total_cmp);
        let usual = depths[depths.len() / 2];
        let fewest = of_kind(one).min(of_kind(two)).max(1);
        let is_rule = pairs.len() >= 3 && pairs.len() * 2 >= fewest;
        for (a, b, depth) in pairs {
            let is_odd = if is_rule { depth > usual * 3.0 + 0.04 } else { depth > 0.012 };
            if is_odd && !told.contains(&(b, a)) {
                told.push((a, b));
                let size = |it: usize| things[it].size.max_element();
                let (a, b) = if size(a) > size(b) { (b, a) } else { (a, b) };
                let more =
                    if is_rule { format!(", and the others {usual:.2}") } else { String::new() };
                breaks.push(Break {
                    thing: a,
                    rule: "into",
                    with: vec![b],
                    why: format!("goes {depth:.2} m into {}{more}", things[b].id),
                    mend: None,
                });
            }
        }
    }
    for (a, it) in contacts.iter().enumerate() {
        let look =
            |it: usize| things[it].traits.iter().find(|it| it.0 == "color").map(|it| it.1.clone());
        for b in it.flush.iter().filter(|b| **b > a && look(**b) != look(a)) {
            breaks.push(Break {
                thing: a,
                rule: "flush",
                with: vec![*b],
                why: format!("shares a surface with {}, and both flicker there", things[*b].id),
                mend: None,
            });
        }
    }
}
