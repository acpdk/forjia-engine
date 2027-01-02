//! People that walk, climb, fall and push.

use forja_core::{Body, Ground, Quat, Ray, Vec3, World, first_divergence};
use forja_schema::{Character, Dig, Entity, EntityPhysics, Motion, Shape, Space, TileMap};

use super::{
    Rule, SECOND, SPACES, after, cube, dynamic, fixed, floor, idle, play, scene, weightless,
};

/// The gap that a character leaves, with a little for rounding.
const GAP: f32 = 0.012;
pub(super) const SHAPES: [Shape; 2] = [Shape::Capsule, Shape::Box];

/// A person of 1.8 metres with the feet at `[x, y]`.
pub(super) fn person(shape: Shape, x: f32, y: f32) -> Entity {
    let physics = EntityPhysics::new(Motion::Character);
    Entity { shape, size: [0.6, 1.8, 0.6], ..cube("person", [x, y + 0.9, 0.0], physics) }
}

/// A fixed box between two corners.
pub(super) fn block(id: &str, [left, bottom]: [f32; 2], [right, top]: [f32; 2]) -> Entity {
    let centre = [(left + right) / 2.0, (bottom + top) / 2.0, 0.0];
    Entity { size: [right - left, top - bottom, 9.0], ..cube(id, centre, fixed()) }
}

/// A slab whose top goes up from the origin at an angle.
pub(super) fn ramp(degrees: f32) -> Entity {
    let (length, thickness) = (20.0, 1.0);
    let turn = Quat::from_rotation_z(degrees.to_radians());
    let centre = turn * Vec3::new(length / 2.0, -thickness / 2.0, 0.0);
    let entity = cube("ramp", centre.to_array(), fixed());
    Entity { size: [length, thickness, 9.0], rotation: [0.0, 0.0, degrees], ..entity }
}

/// Metres up for each metre ahead.
pub(super) fn rise(degrees: f32) -> f32 {
    let ahead = Quat::from_rotation_z(degrees.to_radians()) * Vec3::X;
    ahead.y / ahead.x
}

/// `count` steps up from x = 1, each as deep as `depth`.
pub(super) fn stairs(count: u8, height: f32, depth: f32) -> Vec<Entity> {
    let steps = (0..count).map(|index| {
        let index = f32::from(index);
        let left = 1.0 + index * depth;
        block(&format!("step_{index}"), [left, -1.0], [99.0, (index + 1.0) * height])
    });
    std::iter::once(floor()).chain(steps).collect()
}

pub(super) fn body(world: &mut World<()>) -> &mut Body {
    world.bodies.get_mut("person").unwrap()
}

pub(super) fn walk_right(world: &mut World<()>) {
    body(world).velocity.x = 3.0;
}

pub(super) fn feet(body: &Body) -> f32 {
    body.position.y - body.size.y / 2.0
}

/// The person after some seconds, and the ground under it.
pub(super) fn end(scene: &forja_schema::Scene, seconds: u64, rule: Rule) -> (Body, Option<Ground>) {
    let mut found = None;
    play(scene, seconds * SECOND, rule, |world| {
        found = Some((world.bodies["person"].clone(), world.ground_under("person")));
    });
    found.unwrap()
}

#[test]
fn a_character_falls_stands_and_stays_still_to_the_bit() {
    for space in SPACES {
        for shape in SHAPES {
            let level = scene(space, vec![floor(), person(shape, 0.0, 2.0)]);
            let falling = after(&level, SECOND / 2, super::nothing, "person");
            assert!((falling.velocity.y + 5.0).abs() < 0.01, "{space:?} {shape:?} {falling:?}");
            let (rests, ground) = end(&level, 2, super::nothing);
            assert!((0.0..GAP).contains(&feet(&rests)), "{space:?} {shape:?} {rests:?}");
            assert_eq!(rests.velocity, Vec3::ZERO);
            assert_eq!(ground.as_ref().unwrap().entity, "floor");
            assert!(ground.unwrap().normal.distance(Vec3::Y) < 1e-4);
            assert_eq!(rests, end(&level, 4, super::nothing).0, "{space:?} {shape:?}");
        }
    }
}

#[test]
fn a_character_walks_as_fast_as_the_rules_say_and_stops_at_once() {
    fn rule(world: &mut World<()>) {
        body(world).velocity.x = if world.tick() < 240 { 3.0 } else { 0.0 };
    }
    for space in SPACES {
        for shape in SHAPES {
            let level = scene(space, vec![floor(), person(shape, 0.0, 0.0)]);
            let (person, _) = end(&level, 3, rule);
            assert!((person.position.x - 6.0).abs() < 1e-3, "{space:?} {shape:?} {person:?}");
        }
    }
}

#[test]
fn a_character_goes_up_and_down_stairs_at_its_speed() {
    fn there_and_back(world: &mut World<()>) {
        body(world).velocity.x = if world.tick() < 3 * SECOND { 3.0 } else { -3.0 };
    }
    for space in SPACES {
        for shape in SHAPES {
            for (height, depth) in [(0.05, 0.1), (0.18, 0.28), (0.2, 0.25), (0.29, 0.6)] {
                let mut level = stairs(8, height, depth);
                level.push(person(shape, 0.0, 0.0));
                let level = scene(space, level);
                let context = format!("{space:?} {shape:?} {height} x {depth}");
                let top = 8.0 * height;
                let (up, ground) = end(&level, 3, walk_right);
                assert!((top..top + GAP).contains(&feet(&up)), "{context}: {up:?}");
                assert!((up.position.x - 9.0).abs() < 0.3, "{context}: {}", up.position.x);
                assert!(ground.is_some(), "{context}");
                let mut airborne = 0;
                play(&level, 6 * SECOND, there_and_back, |world| {
                    let flies = world.ground_under("person").is_none();
                    airborne += u32::from(flies);
                });
                assert_eq!(airborne, 0, "{context}: the feet never leave the stairs");
                let (down, _) = end(&level, 6, there_and_back);
                assert!((0.0..GAP).contains(&feet(&down)), "{context}: {down:?}");
            }
        }
    }
}

#[test]
fn a_character_does_not_climb_what_is_higher_than_its_step() {
    for space in SPACES {
        for shape in SHAPES {
            for (step, height, climbs) in [
                (0.3, 0.29, true),
                (0.3, 0.32, false),
                (0.3, 0.6, false),
                (0.0, 0.32, false),
                (0.8, 0.75, true),
                (0.8, 0.85, false),
            ] {
                let mut person = person(shape, 0.0, 0.0);
                let character = Some(Character { step, ..Character::default() });
                person.physics.as_mut().unwrap().character = character;
                let wall = block("wall", [1.0, -1.0], [99.0, height]);
                let (found, _) = end(&scene(space, vec![floor(), wall, person]), 2, walk_right);
                let context = format!("{space:?} {shape:?} step {step} wall {height}: {found:?}");
                assert_eq!(feet(&found) > height - 1e-3, climbs, "{context}");
                if !climbs {
                    assert!((0.0..GAP).contains(&feet(&found)), "{context}");
                    assert!((1.0 - 0.3 - found.position.x - GAP / 2.0).abs() < GAP, "{context}");
                    assert!(
                        found.velocity.x.abs() < 1e-3,
                        "the rules see that it is stopped: {context}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_character_walks_on_slopes_up_to_its_limit_and_slides_down_steeper_ones() {
    for space in SPACES {
        for shape in SHAPES {
            for degrees in [5.0, 20.0, 40.0, 49.0] {
                let context = format!("{space:?} {shape:?} {degrees}");
                let start = person(shape, -1.0, 0.0);
                let level = scene(space, vec![floor(), ramp(degrees), start]);
                let (up, ground) = end(&level, 3, walk_right);
                assert!((up.position.x - 8.0).abs() < 0.05, "{context}: {up:?}");
                let slope = rise(degrees);
                assert!(feet(&up) > 7.0 * slope - 0.5, "{context}: {up:?}");
                let expected = Quat::from_rotation_z(degrees.to_radians()) * Vec3::Y;
                assert!(ground.unwrap().normal.distance(expected) < 1e-3, "{context}");
                let stop: Rule = |world| {
                    body(world).velocity.x = if world.tick() < 240 { 3.0 } else { 0.0 };
                };
                let (early, late) = (end(&level, 3, stop).0, end(&level, 5, stop).0);
                assert_eq!(early, late, "{context}: it does not slip");
            }
            for degrees in [52.0, 60.0, 75.0, 85.0] {
                let context = format!("{space:?} {shape:?} {degrees}");
                let start = person(shape, -1.0, 0.0);
                let level = scene(space, vec![floor(), ramp(degrees), start]);
                let (stopped, _) = end(&level, 3, walk_right);
                assert!((0.0..GAP).contains(&feet(&stopped)), "{context}: {stopped:?}");
                let slope = rise(degrees);
                let above = person(shape, 1.0, slope + 1.5);
                let above = scene(space, vec![floor(), ramp(degrees), above]);
                let stop: Rule = |world| {
                    if world.ground_under("person").is_some() {
                        body(world).velocity.x = 0.0;
                    }
                };
                for rule in [stop, walk_right] {
                    let (slid, ground) = end(&above, 6, rule);
                    assert!((0.0..GAP).contains(&feet(&slid)), "{context}: {slid:?}");
                    assert_eq!(
                        ground.unwrap_or_else(|| panic!("{context} {slid:?}")).entity,
                        "floor",
                        "{context}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_character_jumps_from_the_ground_and_hits_its_head() {
    fn jump(world: &mut World<()>) {
        if world.ground_under("person").is_some() {
            body(world).velocity.y = 5.0;
        }
    }
    for space in SPACES {
        for shape in SHAPES {
            let highest = |level: Vec<Entity>| {
                let (mut highest, mut last) = (0.0_f32, 0.0);
                play(&scene(space, level), SECOND / 2, jump, |world| {
                    let person = &world.bodies["person"];
                    if feet(person) > highest {
                        (highest, last) = (feet(person), person.velocity.y);
                    }
                });
                (highest, last)
            };
            let (free, _) = highest(vec![floor(), person(shape, 0.0, 0.0)]);
            assert!((free - 1.25).abs() < 0.05, "{space:?} {shape:?} {free}");
            let ceiling = block("ceiling", [-5.0, 2.3], [5.0, 3.0]);
            let (low, falls) = highest(vec![floor(), ceiling, person(shape, 0.0, 0.0)]);
            assert!((0.48..0.5).contains(&low), "{space:?} {shape:?} {low}");
            assert_eq!(falls, 0.0, "it falls as soon as it hits: {falls}");
        }
    }
}

#[test]
fn a_character_goes_along_walls_and_stops_in_corners() {
    let rule: Rule = |world| body(world).velocity = Vec3::new(3.0, body(world).velocity.y, -3.0);
    for shape in SHAPES {
        let wall = Entity { size: [0.5, 9.0, 40.0], ..cube("wall", [1.0, 0.0, 0.0], fixed()) };
        let level = vec![floor(), wall.clone(), person(shape, 0.0, 0.0)];
        let (along, _) = end(&scene(Space::Full, level), 2, rule);
        assert!((along.position.z + 6.0).abs() < 0.05, "{shape:?} {along:?}");
        assert!((0.4..0.45).contains(&along.position.x), "{shape:?} {along:?}");
        for degrees in [0.0, 30.0, -30.0] {
            let end_wall = Entity {
                size: [40.0, 9.0, 0.5],
                rotation: [0.0, degrees, 0.0],
                ..cube("end", [0.0, 0.0, -2.0], fixed())
            };
            let level = vec![floor(), wall.clone(), end_wall, person(shape, 0.0, 0.0)];
            let level = scene(Space::Full, level);
            let (corner, _) = end(&level, 3, rule);
            let later = end(&level, 4, rule).0;
            assert!(
                corner.position.distance(later.position) < 1e-3,
                "{shape:?} {degrees}: it shakes"
            );
            assert!((0.0..GAP).contains(&feet(&corner)), "{shape:?} {degrees} {corner:?}");
        }
    }
}

#[test]
fn a_character_does_not_climb_a_wall_nor_enter_it_at_any_speed() {
    for space in SPACES {
        for shape in SHAPES {
            for speed in [0.1_f32, 5.0, 60.0, 399.0] {
                let wall = block("wall", [2.0, -1.0], [2.05, 9.0]);
                let mut start = person(shape, 0.0, 0.0);
                start.values.insert("speed".to_string(), f64::from(speed).into());
                let rule: Rule = |world| {
                    let speed = body(world).number("speed").unwrap() as f32;
                    body(world).velocity.x = speed;
                };
                play(&scene(space, vec![floor(), wall, start]), 3 * SECOND, rule, |world| {
                    let person = &world.bodies["person"];
                    assert!(person.position.x < 1.7, "{space:?} {shape:?} {speed}: {person:?}");
                    assert!(feet(person) < GAP, "{space:?} {shape:?} {speed}: {person:?}");
                });
            }
        }
    }
}

#[test]
fn a_character_follows_what_it_stands_on() {
    let rule: Rule = |world| {
        let up = if world.tick() < SECOND { 1.0 } else { -1.0 };
        world.bodies.get_mut("lift").unwrap().velocity = Vec3::new(0.5, up, 0.0);
    };
    for space in SPACES {
        for shape in SHAPES {
            let lift = cube("lift", [0.0, -0.5, 0.0], EntityPhysics::new(Motion::Kinematic));
            let lift = Entity { size: [4.0, 1.0, 4.0], ..lift };
            let level = scene(space, vec![lift, person(shape, 0.0, 0.0)]);
            for (seconds, height) in [(1, 1.0), (2, 0.0)] {
                let (person, ground) = end(&level, seconds, rule);
                let context = format!("{space:?} {shape:?} {person:?}");
                assert!((feet(&person) - height).abs() < GAP, "{context}");
                assert!((person.position.x - 0.5 * seconds as f32).abs() < 0.01, "{context}");
                assert_eq!(person.velocity, Vec3::ZERO, "it does not walk: {context}");
                assert_eq!(ground.unwrap().entity, "lift");
            }
        }
    }
}

#[test]
fn a_wall_that_moves_pushes_a_character() {
    let rule: Rule = |world| world.bodies.get_mut("wall").unwrap().velocity.x = 1.0;
    for space in SPACES {
        for shape in SHAPES {
            let wall = cube("wall", [-1.0, 1.0, 0.0], EntityPhysics::new(Motion::Kinematic));
            let level = scene(space, vec![floor(), wall, person(shape, 0.0, 0.0)]);
            let (person, _) = end(&level, 3, rule);
            assert!((person.position.x - 2.8).abs() < 0.02, "{space:?} {shape:?} {person:?}");
            assert!((0.0..GAP).contains(&feet(&person)), "{space:?} {shape:?} {person:?}");
        }
    }
}

#[test]
fn a_character_pushes_what_is_light_and_not_what_is_heavy() {
    for space in SPACES {
        for shape in SHAPES {
            let pushed = |density: f32| {
                let crate_ = cube("crate", [1.5, 0.5, 0.0], EntityPhysics { density, ..dynamic() });
                let level = scene(space, vec![floor(), crate_, person(shape, 0.0, 0.0)]);
                let person = end(&level, 3, walk_right).0;
                (after(&level, 3 * SECOND, walk_right, "crate"), person)
            };
            let (light, person) = pushed(200.0);
            assert!(light.position.x > 6.0, "{space:?} {shape:?} {light:?}");
            assert!(light.position.x - person.position.x < 0.9, "{space:?} {shape:?} {person:?}");
            let (heavy, person) = pushed(20_000.0);
            assert!((heavy.position.x - 1.5).abs() < 0.01, "{space:?} {shape:?} {heavy:?}");
            assert!(person.velocity.x.abs() < 1e-3, "{space:?} {shape:?} {person:?}");
        }
    }
}

#[test]
fn what_a_character_touches_is_noticed_and_sensors_do_not_stop_it() {
    for space in SPACES {
        for shape in SHAPES {
            let coin = cube("coin", [2.0, 0.5, 0.0], EntityPhysics { sensor: true, ..fixed() });
            let wall = block("wall", [4.0, 0.0], [5.0, 3.0]);
            let level = scene(space, vec![floor(), coin, wall, person(shape, 0.0, 0.0)]);
            let mut began = Vec::new();
            play(&level, 3 * SECOND, walk_right, |world| {
                began.extend_from_slice(world.began_touching());
                if world.tick() == 3 * SECOND {
                    assert_eq!(world.touching("person"), ["floor", "wall"], "{space:?} {shape:?}");
                }
            });
            let expected = [("coin", "person"), ("person", "wall")];
            let expected = expected.map(|(one, two)| (one.to_string(), two.to_string()));
            assert_eq!(began, expected, "{space:?} {shape:?}");
        }
    }
}

#[test]
fn characters_stop_each_other() {
    let rule: Rule = |world| {
        body(world).velocity.x = 3.0;
        world.bodies.get_mut("other").unwrap().velocity.x = -3.0;
    };
    for space in SPACES {
        for shape in SHAPES {
            let other = Entity { id: "other".to_string(), ..person(shape, 4.0, 0.0) };
            let level = scene(space, vec![floor(), other, person(shape, 0.0, 0.0)]);
            play(&level, 2 * SECOND, rule, |world| {
                let (one, other) = (&world.bodies["person"], &world.bodies["other"]);
                let gap = one.position.distance(other.position);
                let least = if world.tick() < SECOND { 0.54 } else { 0.59 };
                assert!(gap > least, "{space:?} {shape:?} {}: {gap}", world.tick());
                assert!(feet(&world.bodies["person"]) < GAP);
            });
        }
    }
}

#[test]
fn without_gravity_a_character_goes_everywhere_and_along_walls() {
    let rule: Rule = |world| body(world).velocity = Vec3::new(2.0, 2.0, 0.0);
    for space in SPACES {
        for shape in SHAPES {
            let level = vec![block("wall", [1.0, -9.0], [2.0, 9.0]), person(shape, 0.0, 0.0)];
            let (person, ground) = end(&weightless(space, level), 2, rule);
            assert!((person.position.y - 4.9).abs() < 0.05, "{space:?} {shape:?} {person:?}");
            assert!((0.68..0.7).contains(&person.position.x), "{space:?} {shape:?} {person:?}");
            assert_eq!(ground, None);
        }
    }
}

#[test]
fn a_character_walks_on_the_tiles_of_a_map() {
    let rows = ["..........", "......####", "...#######", "##########"];
    let map = TileMap {
        platforms: String::new(),
        rim: None,
        sheet: "rock".to_string(),
        legend: [("#".to_string(), "wall".to_string())].into(),
        rows: rows.map(str::to_string).to_vec(),
    };
    for space in SPACES {
        for shape in SHAPES {
            let ground = Entity {
                size: [10.0, 1.0, 9.0],
                map: Some("ground".to_string()),
                ..cube("ground", [5.0, 0.5, 0.0], fixed())
            };
            let mut level = scene(space, vec![person(shape, 1.0, 0.25)]);
            level.entities.push(ground);
            level.maps.insert("ground".to_string(), map.clone());
            let (person, ground) = end(&level, 2, walk_right);
            assert!((person.position.x - 7.0).abs() < 0.1, "{space:?} {shape:?} {person:?}");
            assert!((0.75..0.75 + GAP).contains(&feet(&person)), "{space:?} {shape:?} {person:?}");
            assert_eq!(ground.unwrap().entity, "ground");
        }
    }
}

#[test]
fn a_character_walks_through_a_hollow_that_was_dug() {
    fn walk(world: &mut World<()>) {
        if world.tick() == 1 {
            // 0.6 deep and 3 wide, with a tunnel under it.
            world.dig("ground", &Dig::Ball { middle: [4.0, 2.2], radius: 2.8 });
            world.dig("ground", &Dig::Line { from: [2.0, -1.6], to: [6.0, -1.6], radius: 0.5 });
        }
        walk_right(world);
    }
    let map = TileMap {
        platforms: String::new(),
        rim: None,
        sheet: "rock".to_string(),
        legend: [("#".to_string(), "wall".to_string())].into(),
        rows: vec!["#".repeat(12); 3],
    };
    for space in SPACES {
        for shape in SHAPES {
            let ground = Entity {
                size: [12.0, 3.0, 9.0],
                map: Some("ground".to_string()),
                ..cube("ground", [5.0, -1.5, 0.0], fixed())
            };
            let mut level = scene(space, vec![person(shape, 1.0, 0.25)]);
            level.entities.push(ground);
            level.maps.insert("ground".to_string(), map.clone());
            let mut lowest = f32::INFINITY;
            play(&level, 3 * SECOND, walk, |world| {
                lowest = lowest.min(feet(&world.bodies["person"]))
            });
            assert!((-0.62..-0.5).contains(&lowest), "{space:?} {shape:?} {lowest}");
            let (person, _) = end(&level, 3, walk);
            assert!(person.position.x > 7.0, "{space:?} {shape:?} {person:?}");
            assert!((0.0..GAP).contains(&feet(&person)), "{space:?} {shape:?} {person:?}");
        }
    }
}

/// Characters that wander at random over boxes that are turned at random.
pub(super) fn rubble(space: Space, seed: u64) -> forja_schema::Scene {
    let mut state = seed;
    let mut random = |low: f32, high: f32| {
        state =
            state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        low + (high - low) * ((state >> 40) as f32 / 16_777_216.0)
    };
    let flat = space == Space::Flat;
    let mut entities = vec![floor()];
    for index in 0..40 {
        let position =
            [random(-8.0, 8.0), random(-0.5, 0.8), if flat { 0.0 } else { random(-8.0, 8.0) }];
        let turn = random(-90.0, 90.0);
        let rotation = if flat { [0.0, 0.0, turn] } else { [random(-90.0, 90.0), 0.0, turn] };
        let size = [random(0.2, 3.0), random(0.1, 1.5), random(0.2, 3.0)];
        let block = cube(&format!("block_{index}"), position, fixed());
        entities.push(Entity { rotation, size, ..block });
    }
    for index in 0..12_u8 {
        let shape = SHAPES[usize::from(index % 2)];
        let mut walker = person(shape, random(-8.0, 8.0), 4.0 + f32::from(index) * 2.0);
        walker.id = format!("walker_{index}");
        walker.tags.insert("walker".to_string());
        if !flat {
            walker.position[2] = random(-8.0, 8.0);
        }
        entities.push(walker);
    }
    scene(space, entities)
}

fn wander(world: &mut World<()>) {
    for id in world.ids_with_tag("walker") {
        if world.tick().is_multiple_of(60) {
            let mut random = || (world.random_u32() % 9) as f32 - 4.0;
            let (x, z) = (random(), random());
            let jumps = world.random_u32().is_multiple_of(4) && world.ground_under(&id).is_some();
            let walker = world.bodies.get_mut(&id).unwrap();
            let up = if jumps { 5.0 } else { walker.velocity.y };
            walker.velocity = Vec3::new(x, up, z);
        }
    }
}

/// Whether something fixed is nearer to the middle of a character than its sides, by a centimetre.
fn is_inside(world: &World<()>, id: &str) -> bool {
    let walker = &world.bodies[id];
    let half = walker.size / 2.0;
    let sides = [(Vec3::X, half.x), (Vec3::Y, half.y), (Vec3::Z, half.z)];
    sides.into_iter().flat_map(|(side, half)| [(side, half), (-side, half)]).any(|(side, half)| {
        let ray = Ray { from: walker.position, direction: side, length: half - 0.01 };
        let hit = world.cast_ray(&ray, id);
        hit.is_some_and(|hit| !world.bodies[&hit.entity].tags.contains("walker"))
    })
}

#[test]
fn wandering_over_rubble_never_enters_the_ground_nor_flies_away() {
    for space in SPACES {
        for seed in 0..6 {
            let level = rubble(space, seed);
            let mut before: Vec<f32> = Vec::new();
            play(&level, 10 * SECOND, wander, |world| {
                let walkers = world.bodies.values().filter(|it| it.tags.contains("walker"));
                let heights: Vec<f32> = walkers.map(feet).collect();
                assert!(heights.iter().all(|it| *it > -0.01), "{space:?} {seed}: {heights:?}");
                // A step of 0.3 metres in one tick, or another that comes up under it.
                let rises = before.iter().zip(&heights).map(|(old, new)| new - old);
                let highest = rises.fold(0.0, f32::max);
                assert!(highest < 0.7, "{space:?} {seed} {}: {highest}", world.tick());
                before = heights;
                let ids = world.ids_with_tag("walker");
                let inside: Vec<&String> = ids.iter().filter(|id| is_inside(world, id)).collect();
                assert!(inside.is_empty(), "{space:?} {seed} {}: {inside:?}", world.tick());
            });
        }
        assert_eq!(
            first_divergence(&super::OneRule(wander), &rubble(space, 9), &idle(600)).unwrap(),
            None
        );
    }
}
