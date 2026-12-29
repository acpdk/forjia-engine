//! Tries the alarm with many changes made by dice, without any agent: `changes SEED COUNT INPUTS
//! SCENE...`. Half of the changes are mistakes and the alarm must tell them. The others are what
//! somebody would do on purpose, and it must say nothing.

#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    reason = "an experiment that no game runs"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use forja_assets::in_parallel;
use forja_eyes::{Level, Thing, Walk, see, see_change};
use glam::{Quat, Vec3};

const SECONDS: f32 = 1.0 / 60.0;
const MISTAKES: [&str; 8] =
    ["raised", "sunk", "shifted", "turned", "resized", "deleted", "doubled", "recoloured"];
const DELIBERATE: [&str; 6] = [
    "group moved",
    "group turned",
    "group copied",
    "group removed",
    "kind recoloured",
    "one thing put elsewhere",
];

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1_u64 << 24) as f32
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }

    fn of(&mut self, count: usize) -> usize {
        ((self.next() * count as f32) as usize).min(count.saturating_sub(1))
    }

    fn sign(&mut self) -> f32 {
        if self.next() < 0.5 { -1.0 } else { 1.0 }
    }
}

type Bounds = [Vec3; 2];

fn bounds(thing: &Thing) -> Bounds {
    let start = [Vec3::INFINITY, Vec3::NEG_INFINITY];
    if thing.triangles.is_empty() {
        return [thing.place - thing.size / 2.0, thing.place + thing.size / 2.0];
    }
    thing.triangles.iter().flatten().fold(start, |[a, b], it| [a.min(*it), b.max(*it)])
}

fn meets(a: Bounds, b: Bounds, room: f32) -> bool {
    (a[0] - room).cmple(b[1]).all() && (b[0] - room).cmple(a[1]).all()
}

fn moved(thing: &mut Thing, by: Vec3) {
    thing.place += by;
    thing.triangles.iter_mut().flatten().for_each(|it| *it += by);
}

fn turned(thing: &mut Thing, around: Vec3, turn: Quat) {
    let to = |it: Vec3| around + turn * (it - around);
    thing.place = to(thing.place);
    thing.turn = turn * thing.turn;
    thing.triangles.iter_mut().flatten().for_each(|it| *it = to(*it));
}

fn recoloured(thing: &mut Thing, color: &str) {
    thing.traits.retain(|it| it.0 != "color");
    thing.traits.push(("color", color.into()));
}

/// A level and what the dice need to know of it.
struct Place {
    name: String,
    old: Level,
    bounds: Vec<Bounds>,
    /// What everything stands on or in.
    is_ground: Vec<bool>,
    /// What touches each thing, apart from the ground.
    beside: Vec<Vec<usize>>,
}

impl Place {
    fn new(scene: &str, inputs: &str) -> Result<Self, String> {
        let (things, walks) = forja_cli::level_of(&eyes::Walks, scene, inputs)?;
        let start = Instant::now();
        let seen = see(&things, &walks, SECONDS);
        let bounds: Vec<Bounds> = things.iter().map(bounds).collect();
        let is_ground = bounds
            .iter()
            .map(|[a, b]| {
                let size = *b - *a;
                size.x * size.z > 12.0 || size.max_element() > 5.0
            })
            .collect();
        let name = scene.rsplit('/').find(|it| *it != "level.json").unwrap_or(scene).to_string();
        println!(
            "{name}: {} things, looked at in {:.2} s",
            things.len(),
            start.elapsed().as_secs_f32()
        );
        let is_ground: Vec<bool> = is_ground;
        let is_part = |it: usize| !is_ground[it] && !things[it].moves;
        let beside = (0..things.len())
            .map(|one| {
                let all = (0..things.len()).filter(|it| is_part(*it) && *it != one);
                all.filter(|it| meets(bounds[one], bounds[*it], 0.015)).collect()
            })
            .collect();
        Ok(Self { name, old: Level { things, walks, seen }, bounds, is_ground, beside })
    }

    fn is_fit(&self, it: usize) -> bool {
        let thing = &self.old.things[it];
        !self.is_ground[it] && !thing.moves && !thing.triangles.is_empty()
    }

    /// What touches a thing and what touches that, but not through the ground or a wall.
    fn group(&self, first: usize) -> Option<Vec<usize>> {
        let mut all = BTreeSet::from([first]);
        let mut open = vec![first];
        while let Some(one) = open.pop() {
            open.extend(self.beside[one].iter().copied().filter(|it| all.insert(*it)));
            if all.len() > 60 {
                return None;
            }
        }
        Some(all.into_iter().collect())
    }

    /// Whether nothing but the ground is where the things are now.
    fn is_free(&self, things: &[Thing], apart_from: &[usize]) -> bool {
        things.iter().all(|it| {
            let now = bounds(it);
            (0..self.bounds.len()).all(|it| {
                // What it stands on is not in its way.
                let is_under = self.bounds[it][1].y < now[0].y + 0.02;
                is_under || apart_from.contains(&it) || !meets(now, self.bounds[it], 0.05)
            })
        })
    }

    /// Whether what each thing stood on is still under it: the same height under its middle and ends.
    fn is_on_ground(&self, group: &[usize], now: &[Thing]) -> bool {
        group.iter().zip(now).all(|(was, it)| {
            let low = self.bounds[*was][0].y;
            let holders: Vec<usize> = (0..self.bounds.len())
                .filter(|it| {
                    !group.contains(it) && meets(self.bounds[*was], self.bounds[*it], 0.015)
                })
                .collect();
            let now = bounds(it);
            // What is held from the side or from above cannot go anywhere.
            // The middle of the group may stand on the rest of it.
            let is_held = !holders.is_empty()
                || group
                    .iter()
                    .any(|it| it != was && meets(self.bounds[*was], self.bounds[*it], 0.015));
            is_held
                && holders.iter().all(|it| {
                    let [a, b] = self.bounds[*it];
                    (b.y - low).abs() < 0.015
                        && a.x <= now[0].x
                        && a.z <= now[0].z
                        && b.x >= now[1].x
                        && b.z >= now[1].z
                })
        })
    }
}

struct Trial {
    change: &'static str,
    is_mistake: bool,
    what: String,
    /// Any of these tells it.
    accepted: BTreeSet<String>,
    things: Vec<Thing>,
}

/// A mistake with one thing.
fn mistake(place: &Place, change: &'static str, dice: &mut Dice) -> Option<Trial> {
    let index = dice.of(place.old.things.len());
    if !place.is_fit(index) {
        return None;
    }
    // Alone on the ground, nothing in the level says that it should be elsewhere.
    if matches!(change, "shifted" | "turned" | "deleted") && place.beside[index].is_empty() {
        return None;
    }
    let mut things = place.old.things.clone();
    let id = things[index].id.clone();
    let mut accepted = BTreeSet::from([id.clone()]);
    let mut what = id.clone();
    let near = (0..things.len())
        .filter(|it| *it != index && meets(place.bounds[index], place.bounds[*it], 0.03));
    // Its neighbours tell it too, but not the floor.
    accepted.extend(near.filter(|it| !place.is_ground[*it]).map(|it| things[it].id.clone()));
    let kin = |it: &&Thing| it.kind() == things[index].kind();
    match change {
        "raised" | "sunk" => {
            let by = dice.between(0.05, 0.3) * if change == "sunk" { -1.0 } else { 1.0 };
            what += &format!(" {by:+.2} m");
            moved(&mut things[index], Vec3::Y * by);
        }
        "shifted" => {
            let way = Quat::from_rotation_y(dice.between(0.0, std::f32::consts::TAU)) * Vec3::X;
            let by = way * dice.between(0.05, 0.3);
            what += &format!(" {:.2} m", by.length());
            moved(&mut things[index], by);
        }
        "turned" => {
            let by = dice.between(10.0, 90.0) * dice.sign();
            // A ball or a post looks the same.
            let size = things[index].size;
            if things[index].model.is_none() && (size.x - size.z).abs() < 0.02 {
                return None;
            }
            what += &format!(" {by:.0} degrees");
            let around = things[index].place;
            turned(&mut things[index], around, Quat::from_rotation_y(by.to_radians()));
        }
        "resized" => {
            let by =
                if dice.next() < 0.5 { dice.between(0.6, 0.85) } else { dice.between(1.2, 1.6) };
            what += &format!(" x{by:.2}");
            let thing = &mut things[index];
            thing.size *= by;
            let place = thing.place;
            thing.triangles.iter_mut().flatten().for_each(|it| *it = place + (*it - place) * by);
        }
        "deleted" => {
            if things.iter().filter(kin).count() < 3 {
                return None;
            }
            things.remove(index);
        }
        "doubled" => {
            let mut twin = things[index].clone();
            twin.id = format!("{}_999", twin.kind());
            accepted.insert(twin.id.clone());
            things.push(twin);
        }
        _ => {
            let color = |it: &Thing| it.traits.iter().find(|it| it.0 == "color").cloned();
            let own = color(&things[index]);
            if things.iter().filter(kin).count() < 3
                || things.iter().filter(kin).any(|it| color(it) != own)
            {
                return None;
            }
            recoloured(&mut things[index], "[0.9, 0.1, 0.8]");
        }
    }
    if let Some(it) = things.get(index).filter(|it| it.id == id) {
        let now = bounds(it);
        let met = (0..place.bounds.len())
            .filter(|it| !place.is_ground[*it] && meets(now, place.bounds[*it], 0.0));
        accepted.extend(met.map(|it| place.old.things[it].id.clone()));
    }
    Some(Trial { change, is_mistake: true, what, accepted, things })
}

/// A change that leaves the level well.
fn deliberate(place: &Place, change: &'static str, dice: &mut Dice) -> Option<Trial> {
    let index = dice.of(place.old.things.len());
    if !place.is_fit(index) {
        return None;
    }
    let things = &place.old.things;
    let id = things[index].id.clone();
    let mut group = place.group(index)?;
    let mut what = format!("{id} with {} more", group.len() - 1);
    let way = Quat::from_rotation_y(dice.between(0.0, std::f32::consts::TAU)) * Vec3::X;
    let things = match change {
        "group moved" | "group turned" | "group copied" | "one thing put elsewhere" => {
            if change == "one thing put elsewhere" {
                let [low, high] = place.bounds[index];
                let is_over = |it: usize| {
                    it != index && meets([low + Vec3::Y * 0.02, high], place.bounds[it], 0.015)
                };
                // Nothing is on it or beside it.
                if (0..things.len()).any(is_over) {
                    return None;
                }
                group = vec![index];
                what = id;
            }
            let mut now: Vec<Thing> = group.iter().map(|it| things[*it].clone()).collect();
            // One thing turned alone is what the other half calls a mistake.
            if change == "group turned" && group.len() < 2 {
                return None;
            }
            if change == "group turned" {
                let ends = group.iter().map(|it| place.bounds[*it]);
                let [a, b] = ends.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])?;
                let turn = Quat::from_rotation_y((90.0 * dice.sign()).to_radians());
                now.iter_mut().for_each(|it| turned(it, (a + b) / 2.0, turn));
            } else {
                // Farther than what would be a mistake.
                let by = way * dice.between(0.75, 3.0);
                what += &format!(" {:.1} m", by.length());
                now.iter_mut().for_each(|it| moved(it, by));
            }
            let apart_from: &[usize] = if change == "group copied" { &[] } else { &group };
            if !place.is_free(&now, apart_from) || !place.is_on_ground(&group, &now) {
                return None;
            }
            let mut things = things.clone();
            if change == "group copied" {
                let mut last: BTreeMap<String, usize> = BTreeMap::new();
                for mut it in now {
                    let kind = it.kind().to_string();
                    let count = last.entry(kind.clone()).or_insert(900);
                    *count += 1;
                    it.id = format!("{kind}_{count}");
                    things.push(it);
                }
            } else {
                group.iter().zip(now).for_each(|(index, it)| things[*index] = it);
            }
            things
        }
        "group removed" => {
            let mut things = things.clone();
            let mut index = 0;
            things.retain(|_| {
                index += 1;
                !group.contains(&(index - 1))
            });
            things
        }
        _ => {
            let kind = things[index].kind().to_string();
            what = kind.clone();
            let mut things = things.clone();
            let color = "[0.9, 0.1, 0.8]";
            things.iter_mut().filter(|it| it.kind() == kind).for_each(|it| recoloured(it, color));
            things
        }
    };
    Some(Trial { change, is_mistake: false, what, accepted: BTreeSet::new(), things })
}

fn main() {
    let mut words = std::env::args().skip(1);
    let mut number = || words.next().and_then(|it| it.parse::<u64>().ok()).unwrap_or(1);
    let (seed, count) = (number(), number());
    let Some(inputs) = words.next() else { return println!("changes SEED COUNT INPUTS SCENE...") };
    let mut places = Vec::new();
    for scene in words {
        match Place::new(&scene, &inputs) {
            Ok(it) => places.push(it),
            Err(error) => return println!("{scene}: {error}"),
        }
    }
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    (0..20).for_each(|_| _ = dice.next());
    let mut works: Vec<(usize, u64, bool, &'static str)> = Vec::new();
    for (index, _) in places.iter().enumerate() {
        for (is_mistake, changes) in [(true, &MISTAKES[..]), (false, &DELIBERATE[..])] {
            for change in changes {
                // The ground of the village is not flat, so nothing can go elsewhere at its height.
                let goes = matches!(*change, "group moved" | "group turned" | "group copied");
                if places[index].name == "hill" && (goes || *change == "one thing put elsewhere") {
                    continue;
                }
                for _ in 0..count {
                    works.push((index, dice.0, is_mistake, change));
                    _ = dice.next();
                }
            }
        }
    }
    let done = in_parallel(&works, |(index, seed, is_mistake, change)| {
        // Seeds that follow each other must not give the same things.
        let mut dice = Dice(seed.wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ (seed >> 29) | 1);
        (0..9).for_each(|_| _ = dice.next());
        let place = &places[*index];
        let make = if *is_mistake { mistake } else { deliberate };
        let begin = Instant::now();
        let trial = (0..1500).find_map(|_| make(place, change, &mut dice))?;
        let made = begin.elapsed().as_secs_f32();
        let walks: Vec<Walk> = place.old.walks.clone();
        let start = Instant::now();
        let (new, alarm) = see_change(&place.old, trial.things, walks, SECONDS);
        let seconds = start.elapsed().as_secs_f32();
        let ids: Vec<String> = alarm.broken.iter().map(|it| new.things[*it].id.clone()).collect();
        let is_told = ids.iter().any(|it| trial.accepted.contains(it));
        let is_right = if trial.is_mistake { is_told } else { ids.is_empty() };
        let others = ids.iter().filter(|it| !trial.accepted.contains(*it)).count();
        Some((
            place.name.clone(),
            trial.is_mistake,
            trial.change,
            trial.what,
            is_right,
            others,
            alarm.text,
            seconds,
            made,
        ))
    });
    let mut table: BTreeMap<(bool, &str, String), (usize, usize, usize)> = BTreeMap::new();
    let mut whole = 0.0;
    let mut making = 0.0;
    let mut ran = 0;
    for (name, is_mistake, change, what, is_right, others, text, seconds, made) in
        done.into_iter().flatten()
    {
        let row = table.entry((!is_mistake, change, name.clone())).or_default();
        row.0 += 1;
        row.1 += usize::from(is_right);
        row.2 += others;
        whole += seconds;
        making += made;
        ran += 1;
        if !is_right || (is_mistake && others > 0) {
            let first = text.replace('\n', " | ");
            println!("- {name}, {change}, {what}: {}", first.chars().take(260).collect::<String>());
        }
    }
    println!("\nchange, level: tried, right, other things told");
    for ((_, change, name), (tried, right, others)) in &table {
        println!("{change}, {name}: {tried}, {right}, {others}");
    }
    for is_deliberate in [false, true] {
        let of = |pick: fn(&(usize, usize, usize)) -> usize| -> usize {
            table.iter().filter(|it| it.0.0 == is_deliberate).map(|it| pick(it.1)).sum()
        };
        println!(
            "{}: {} tried, {} right, {} other things told",
            if is_deliberate { "deliberate" } else { "mistakes" },
            of(|it| it.0),
            of(|it| it.1),
            of(|it| it.2)
        );
    }
    println!(
        "{:.2} s for each change, and {:.2} s to make it up",
        whole / ran.max(1) as f32,
        making / ran.max(1) as f32
    );
}
