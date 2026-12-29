//! What the alarm tells of a change and what it leaves out.

#![allow(clippy::arithmetic_side_effects, reason = "a test")]

use forja_eyes::{Level, Thing, see, see_change};
use glam::{Quat, Vec3};

const SECONDS: f32 = 1.0 / 60.0;

fn box_of(id: &str, place: Vec3, size: Vec3) -> Thing {
    let corner = |n: usize| {
        let side = |bit: usize| if n & bit == 0 { -0.5 } else { 0.5 };
        place + size * Vec3::new(side(1), side(2), side(4))
    };
    // Two triangles for each face, seen from outside.
    let faces =
        [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    let triangles = faces
        .iter()
        .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
        .map(|it| it.map(corner))
        .collect();
    let traits = vec![("shape", "box".to_string()), ("color", "[1, 1, 1]".to_string())];
    Thing {
        id: id.into(),
        model: None,
        place,
        turn: Quat::IDENTITY,
        size,
        traits,
        triangles,
        moves: false,
    }
}

/// Five tables in a row with a cup on each.
fn room() -> Vec<Thing> {
    let mut things = vec![box_of("floor_1", Vec3::new(0.0, -0.1, 0.0), Vec3::new(40.0, 0.2, 40.0))];
    for n in 0..5_u8 {
        let x = f32::from(n) * 3.0 - 6.0;
        let name = |kind: &str| format!("{kind}_{}", n + 1);
        things.push(box_of(&name("table"), Vec3::new(x, 0.4, 0.0), Vec3::new(1.6, 0.8, 0.8)));
        things.push(box_of(&name("cup"), Vec3::new(x + 0.5, 0.85, 0.1), Vec3::splat(0.1)));
    }
    things
}

fn after(change: impl Fn(&mut Vec<Thing>)) -> Vec<String> {
    let things = room();
    let seen = see(&things, &[], SECONDS);
    let old = Level { things, walks: Vec::new(), seen };
    let mut things = room();
    change(&mut things);
    let (new, alarm) = see_change(&old, things, Vec::new(), SECONDS);
    alarm.broken.iter().filter_map(|it| new.things.get(*it)).map(|it| it.id.clone()).collect()
}

fn put(things: &mut [Thing], id: &str, by: Vec3) {
    for it in things.iter_mut().filter(|it| it.id == id) {
        *it = box_of(id, it.place + by, it.size);
    }
}

#[test]
fn says_nothing_of_no_change() {
    assert_eq!(after(|_| ()), [""; 0]);
}

#[test]
fn tells_a_thing_in_the_air() {
    assert_eq!(after(|it| put(it, "cup_3", Vec3::Y * 0.1)), ["cup_3"]);
}

#[test]
fn tells_what_lost_its_support() {
    assert_eq!(after(|it| it.retain(|it| it.id != "table_2")), ["cup_2"]);
}

#[test]
fn tells_two_things_in_one_place() {
    let twin = |things: &mut Vec<Thing>| {
        let copy = things.iter().find(|it| it.id == "table_4").cloned();
        things.extend(copy.map(|it| Thing { id: "table_9".into(), ..it }));
    };
    assert!(after(twin).contains(&"table_9".to_string()));
}

#[test]
fn says_nothing_of_a_table_moved_with_its_cup() {
    let away = |things: &mut Vec<Thing>| {
        put(things, "table_5", Vec3::new(0.0, 0.0, 5.0));
        put(things, "cup_5", Vec3::new(0.0, 0.0, 5.0));
    };
    assert_eq!(after(away), [""; 0]);
}

#[test]
fn says_nothing_of_a_table_removed_with_its_cup() {
    assert_eq!(after(|it| it.retain(|it| !it.id.ends_with("_5"))), [""; 0]);
}

#[test]
fn says_nothing_of_a_color_changed_in_all_of_a_kind() {
    let paint = |things: &mut Vec<Thing>| {
        for it in things.iter_mut().filter(|it| it.id.starts_with("cup")) {
            it.traits = vec![("shape", "box".to_string()), ("color", "[1, 0, 0]".to_string())];
        }
    };
    assert_eq!(after(paint), [""; 0]);
}
