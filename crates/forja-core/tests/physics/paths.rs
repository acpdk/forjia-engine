//! The way that a character finds, and whether it can walk it.

use forja_core::{Path, Trip, Vec3, World};
use forja_schema::{Character, Entity, EntityPhysics, Motion, Scene, Shape, Space};

use super::characters::{SHAPES, block, person, ramp, rubble, stairs};
use super::lands::{height, hills, with_land};
use super::platforms::PLATFORM;
use super::tiles::{level as tiled, rows};
use super::{SECOND, SPACES, at_the_start, cube, dynamic, fixed, floor, play, scene, weightless};

/// To a place at the height of the middle of a person that stands on `y`.
fn to(x: f32, y: f32, z: f32) -> Trip {
    Trip { farthest: 40.0, ..Trip::to(Vec3::new(x, y + 0.9, z)) }
}

fn path(level: &Scene, trip: Trip) -> Path {
    let mut found = None;
    at_the_start(level, |world| found = world.find_path("person", trip));
    found.unwrap()
}

/// Goes to one mark after another at 3 metres per second.
fn follow_the_marks(world: &mut World<()>) {
    let person = &world.bodies["person"];
    let next = person.number("next").unwrap_or(0.0);
    let Some(mark) = world.bodies.get(&format!("mark_{next}")) else {
        let person = world.bodies.get_mut("person").unwrap();
        let flies = person.flag("flies").unwrap_or(false);
        person.velocity *= if flies { Vec3::ZERO } else { Vec3::Y };
        return;
    };
    let flies = person.flag("flies").unwrap_or(false);
    let ahead = if flies { Vec3::ONE } else { Vec3::new(1.0, 0.0, 1.0) };
    let missing = (mark.position - person.position) * ahead;
    let fall = person.velocity * (Vec3::ONE - ahead);
    let person = world.bodies.get_mut("person").unwrap();
    person.velocity = (missing * 120.0).clamp_length_max(3.0) + fall;
    if missing.length() < 0.05 {
        person.set("next", next + 1.0);
    }
}

/// How far from the end of the path the person is after following it for some seconds.
fn left_after(level: &Scene, path: &Path, seconds: u64) -> f32 {
    let mut level = level.clone();
    let flies = level.physics.as_ref().unwrap().gravity == [0.0; 3];
    let person = level.entities.iter_mut().find(|it| it.id == "person").unwrap();
    person.values.insert("flies".to_string(), flies.into());
    for (index, point) in path.points.iter().enumerate() {
        let mark = cube(&format!("mark_{index}"), point.to_array(), fixed());
        level.entities.push(Entity { physics: None, ..mark });
    }
    let mut left = f32::MAX;
    play(&level, seconds * SECOND, follow_the_marks, |world| {
        left = world.bodies["person"].position.distance(*path.points.last().unwrap());
    });
    left
}

fn wall(id: &str, centre: [f32; 3], size: [f32; 3]) -> Entity {
    Entity { size, ..cube(id, centre, fixed()) }
}

#[test]
fn in_an_open_field_the_way_is_a_straight_line() {
    for space in SPACES {
        for shape in SHAPES {
            let level = scene(space, vec![floor(), person(shape, 0.0, 0.0)]);
            let found = path(&level, to(6.13, 0.0, 0.0));
            assert!(found.arrives, "{space:?} {shape:?}");
            assert_eq!(found.points.len(), 1, "{space:?} {shape:?} {found:?}");
            assert!((found.points[0].x - 6.13).abs() < 0.02, "{space:?} {shape:?} {found:?}");
        }
    }
}

#[test]
fn a_path_goes_round_walls_and_through_a_door_a_little_wider_than_the_character() {
    // Two walls across the field with a door of 0.7 metres in each one, at opposite sides.
    let walls = |shift: f32| {
        vec![
            floor(),
            wall("a1", [2.0, 1.0, -5.35 + shift], [0.2, 2.0, 5.0]),
            wall("a2", [2.0, 1.0, 5.35 + shift], [0.2, 2.0, 15.0]),
            wall("b1", [4.0, 1.0, 5.35 + shift], [0.2, 2.0, 5.0]),
            wall("b2", [4.0, 1.0, -5.0 + shift], [0.2, 2.0, 15.0]),
        ]
    };
    for shape in SHAPES {
        for shift in [0.0, 0.04, 0.11, 0.17, 0.23, 0.29] {
            let level = [walls(shift), vec![person(shape, 0.0, 0.0)]].concat();
            let level = scene(Space::Full, level);
            let found = path(&level, to(6.0, 0.0, 0.0));
            assert!(found.arrives, "{shape:?} {shift} {found:?}");
            assert!(found.points.len() < 12, "{shape:?} {shift} {found:?}");
            let left = left_after(&level, &found, 20);
            assert!(left < 0.1, "{shape:?} {shift}: {left} {found:?}");
        }
    }
}

#[test]
fn a_path_climbs_what_the_character_can_and_finds_the_ramp_for_the_rest() {
    for space in SPACES {
        for shape in SHAPES {
            let mut level = stairs(8, 0.2, 0.3);
            level.push(person(shape, 0.0, 0.0));
            let level = scene(space, level);
            let found = path(&level, to(5.0, 1.6, 0.0));
            assert!(found.arrives, "{space:?} {shape:?} {found:?}");
            assert!((feet_of(&found) - 1.6).abs() < 0.02, "{space:?} {shape:?} {found:?}");
            assert!(left_after(&level, &found, 5) < 0.1, "{space:?} {shape:?} {found:?}");
        }
    }
    // A platform of one metre with a ramp behind it.
    for shape in SHAPES {
        let platform = wall("platform", [5.0, 0.5, 0.0], [4.0, 1.0, 4.0]);
        let mut slope = ramp(30.0);
        slope.size = [4.0, 1.0, 2.0];
        slope.position = [8.3, -0.3, 0.0];
        slope.rotation = [0.0, 0.0, -30.0];
        let level = vec![floor(), platform, slope, person(shape, 0.0, 0.0)];
        let level = scene(Space::Full, level);
        let found = path(&level, to(5.0, 1.0, 0.0));
        assert!(found.arrives, "{shape:?} {found:?}");
        assert!(found.points.iter().any(|it| it.x > 7.0), "{shape:?} {found:?}");
        assert!(left_after(&level, &found, 12) < 0.1, "{shape:?} {found:?}");
    }
}

fn feet_of(path: &Path) -> f32 {
    path.points.last().unwrap().y - 0.9
}

#[test]
fn without_a_way_it_goes_as_near_as_it_can() {
    for space in SPACES {
        for shape in SHAPES {
            let table = block("table", [4.0, 0.0], [6.0, 2.0]);
            let level = scene(space, vec![floor(), table, person(shape, 0.0, 0.0)]);
            let found = path(&level, to(5.0, 2.0, 0.0));
            assert!(!found.arrives, "{space:?} {shape:?}");
            let end = found.points.last().unwrap();
            let away = (end.x - 5.0).abs();
            assert!((1.3..1.8).contains(&away), "{space:?} {shape:?} {found:?}");
            assert!(left_after(&level, &found, 9) < 0.1);
            let near = path(&level, Trip { farthest: 2.0, ..to(30.0, 0.0, 0.0) });
            let end = near.points.last().unwrap();
            assert!(!near.arrives && (1.6..=2.0).contains(&end.x), "{near:?}");
        }
    }
}

#[test]
fn it_only_falls_from_as_high_as_it_may() {
    for space in SPACES {
        for shape in SHAPES {
            let ledge = block("ledge", [-4.0, 0.0], [2.0, 1.5]);
            let level = scene(space, vec![floor(), ledge, person(shape, 0.0, 1.5)]);
            let stays = path(&level, to(5.0, 0.0, 0.0));
            assert!(!stays.arrives && (feet_of(&stays) - 1.5).abs() < 0.02, "{stays:?}");
            let falls = path(&level, Trip { drop: 1.6, ..to(5.0, 0.0, 0.0) });
            assert!(falls.arrives, "{space:?} {shape:?} {falls:?}");
            assert!(left_after(&level, &falls, 5) < 0.1, "{space:?} {shape:?} {falls:?}");
        }
    }
}

#[test]
fn a_bridge_and_what_is_under_it_are_two_places() {
    for shape in SHAPES {
        let bridge = wall("bridge", [4.0, 2.2, 0.0], [4.0, 0.4, 2.0]);
        let level = vec![floor(), bridge, person(shape, 0.0, 0.0)];
        let level = scene(Space::Full, level);
        let under = path(&level, to(4.0, 0.0, 0.0));
        assert!(under.arrives && under.points.len() == 1, "{under:?}");
        assert!(!path(&level, to(4.0, 2.4, 0.0)).arrives);
    }
}

#[test]
fn a_door_counts_where_it_is_and_what_moves_by_itself_does_not() {
    // Too near to go round the ends of the corridor.
    let ahead = Trip { farthest: 8.0, ..to(6.0, 0.0, 0.0) };
    let corridor = |door: Entity, shape| {
        let left = wall("left", [5.0, 1.0, -1.0], [30.0, 2.0, 0.5]);
        let right = wall("right", [5.0, 1.0, 1.0], [30.0, 2.0, 0.5]);
        scene(Space::Full, vec![floor(), left, right, door, person(shape, 0.0, 0.0)])
    };
    let door = |height: f32, physics| Entity {
        size: [0.2, 2.0, 1.5],
        ..cube("door", [3.0, height, 0.0], physics)
    };
    for shape in SHAPES {
        for motion in [Motion::Kinematic, Motion::Fixed] {
            let closed = corridor(door(1.0, EntityPhysics::new(motion)), shape);
            assert!(!path(&closed, ahead).arrives, "{shape:?} {motion:?}");
            let open = corridor(door(3.1, EntityPhysics::new(motion)), shape);
            assert!(path(&open, ahead).arrives, "{shape:?} {motion:?}");
        }
        let physics = EntityPhysics { sensor: true, ..fixed() };
        assert!(path(&corridor(door(1.0, physics), shape), ahead).arrives);
        assert!(path(&corridor(door(1.0, dynamic()), shape), ahead).arrives);
        let other = Entity { id: "other".to_string(), ..person(shape, 3.0, 0.0) };
        let crowd = corridor(other, shape);
        assert!(path(&crowd, ahead).arrives, "{shape:?}");
    }
}

#[test]
fn without_gravity_a_path_goes_every_way() {
    for space in SPACES {
        for shape in SHAPES {
            // A wall with its only end above.
            let wall = block("wall", [2.0, -30.0], [2.4, 3.0]);
            let wall = Entity { size: [0.4, 33.0, 50.0], ..wall };
            let level = weightless(space, vec![wall, person(shape, 0.0, 0.0)]);
            let found = path(&level, to(5.0, 0.0, 0.0));
            assert!(found.arrives, "{space:?} {shape:?} {found:?}");
            assert!(found.points.iter().any(|it| it.y > 3.5), "{space:?} {shape:?} {found:?}");
            assert!(left_after(&level, &found, 10) < 0.1, "{space:?} {shape:?} {found:?}");
        }
    }
}

#[test]
fn only_a_character_on_the_ground_has_a_path() {
    let level = scene(
        Space::Full,
        vec![floor(), cube("crate", [3.0, 0.5, 0.0], dynamic()), person(Shape::Capsule, 0.0, 9.0)],
    );
    at_the_start(&level, |world| {
        for id in ["crate", "person", "nobody"] {
            assert_eq!(world.find_path(id, to(1.0, 0.0, 0.0)), None, "{id}");
        }
    });
    let level = scene(Space::Full, vec![floor(), person(Shape::Capsule, 0.0, 0.0)]);
    at_the_start(&level, |world| {
        for wrong in [f32::NAN, f32::INFINITY] {
            assert_eq!(world.find_path("person", to(wrong, 0.0, 0.0)), None);
        }
        assert_eq!(
            world.find_path("person", Trip { farthest: f32::NAN, ..to(1.0, 0.0, 0.0) }),
            None
        );
        assert!(
            world
                .find_path("person", Trip { drop: f32::INFINITY, ..to(1.0, 0.0, 0.0) })
                .unwrap()
                .arrives
        );
    });
}

/// Boxes turned at random: what it finds can be walked.
#[test]
fn a_character_walks_the_paths_that_it_finds() {
    let mut found_ways = 0;
    for space in SPACES {
        for seed in 0..12 {
            let mut level = rubble(space, seed);
            level.entities.retain(|entity| !entity.id.starts_with("walker"));
            level.entities.push(person(SHAPES[seed as usize % 2], -12.0, 0.0));
            let trip = Trip { farthest: 60.0, drop: 0.5, ..to(12.0, 0.0, 0.0) };
            let found = path(&level, trip);
            if found.points.is_empty() {
                continue;
            }
            found_ways += u32::from(found.arrives);
            let left = left_after(&level, &found, 25);
            assert!(left < 0.1, "{space:?} {seed}: {left} from the end of {found:?}");
        }
    }
    assert!(found_ways > 8, "{found_ways}");
}

/// The path, how low the person gets on it and whether it was in the air.
fn walked(level: &Scene, trip: Trip) -> (Path, f32, bool) {
    let found = path(level, trip);
    let mut level = level.clone();
    for (index, point) in found.points.iter().enumerate() {
        let mark = cube(&format!("mark_{index}"), point.to_array(), fixed());
        level.entities.push(Entity { physics: None, ..mark });
    }
    let (mut lowest, mut flew) = (f32::MAX, false);
    play(&level, 12 * SECOND, follow_the_marks, |world| {
        lowest = lowest.min(super::characters::feet(&world.bodies["person"]));
        flew |= world.ground_under("person").is_none();
    });
    (found, lowest, flew)
}

#[test]
fn a_path_does_not_go_over_a_hole() {
    for shape in SHAPES {
        for index in 0..10_u8 {
            let shift = f32::from(index) * 0.06;
            // A bridge with a corner.
            let one = wall("one", [3.0 + shift, -0.5, 0.0], [8.0, 1.0, 1.0]);
            let two = wall("two", [6.5 + shift, -0.5, 3.5], [1.0, 1.0, 6.0]);
            let level = scene(Space::Full, vec![one, two, person(shape, 0.0, 0.0)]);
            let (found, lowest, _) = walked(&level, to(6.5 + shift, 0.0, 6.0));
            assert!(found.arrives && lowest > -0.1, "{shape:?} {shift}: {lowest} {found:?}");
            for space in SPACES {
                for gap in [0.7, 0.8, 0.9] {
                    let before = block("before", [-9.0, -1.0], [1.5 + shift, 0.0]);
                    let after = block("after", [1.5 + shift + gap, -1.0], [15.0, 0.0]);
                    let level = scene(space, vec![before, after, person(shape, 0.0, 0.0)]);
                    let found = path(&level, to(5.0, 0.0, 0.0));
                    assert!(!found.arrives, "{space:?} {shape:?} {shift} {gap}: {found:?}");
                }
            }
        }
    }
}

#[test]
fn a_path_does_not_go_down_a_ledge_without_leave() {
    let sizes = [
        ([0.6, 1.8, 0.6], 0.0, 50.0, 0.3),
        ([0.6, 1.8, 0.6], 0.3, 80.0, 0.85),
        ([2.8, 3.0, 2.8], 0.3, 50.0, 1.4),
    ];
    for space in SPACES {
        for shape in SHAPES {
            for (size, step, slope, height) in sizes {
                let ledge = block("ledge", [-9.0, 0.0], [0.0, height]);
                let physics = EntityPhysics {
                    character: Some(Character { step, slope }),
                    ..EntityPhysics::new(Motion::Character)
                };
                let middle = height + size[1] / 2.0;
                let person = cube("person", [-4.0, middle, 0.0], physics);
                let person = Entity { shape, size, ..person };
                let level = scene(space, vec![floor(), ledge, person]);
                let found = path(&level, Trip::to(Vec3::new(6.0, size[1] / 2.0, 0.0)));
                assert!(!found.arrives, "{space:?} {shape:?} {height}: {found:?}");
            }
        }
    }
}

#[test]
fn it_stops_as_near_as_it_is_asked() {
    for space in SPACES {
        for shape in SHAPES {
            let chest = block("chest", [4.5, 0.0], [5.5, 1.5]);
            let level = scene(space, vec![floor(), chest, person(shape, 0.0, 0.0)]);
            assert!(!path(&level, to(5.0, 0.0, 0.0)).arrives);
            let found = path(&level, Trip { near: 1.0, ..to(5.0, 0.0, 0.0) });
            let end = found.points.last().unwrap().x;
            assert!(found.arrives && (4.0..4.2).contains(&end), "{space:?} {shape:?} {found:?}");
            let already = path(&level, Trip { near: 9.0, ..to(5.0, 0.0, 0.0) });
            assert!(already.arrives && already.points.is_empty(), "{already:?}");
        }
    }
}

#[test]
fn it_does_not_arrive_under_the_floor_of_its_target() {
    let upper = wall("upper", [5.0, 2.3, 0.0], [6.0, 0.2, 4.0]);
    let level = scene(Space::Full, vec![floor(), upper, person(Shape::Capsule, 0.0, 0.0)]);
    let coin = Trip { farthest: 9.0, ..Trip::to(Vec3::new(5.0, 2.5, 0.0)) };
    assert!(!path(&level, coin).arrives);
}

#[test]
fn a_low_character_looks_as_far_as_a_high_one() {
    let wall = wall("wall", [2.0, 1.0, 0.0], [0.2, 2.0, 12.0]);
    let robot = Entity { size: [0.4, 0.08, 0.4], ..person(Shape::Box, 0.0, -0.85) };
    let level = scene(Space::Full, vec![floor(), wall, robot]);
    assert!(path(&level, Trip::to(Vec3::new(4.0, 0.05, 0.0))).arrives);
}

#[test]
fn a_search_without_end_gives_up() {
    let level = weightless(Space::Full, vec![floor(), person(Shape::Capsule, 0.0, 3.0)]);
    let found = path(&level, Trip { farthest: f32::INFINITY, ..to(5.0, -9.0, 0.0) });
    assert!(!found.arrives && found.gave_up, "{found:?}");
}

#[test]
fn in_2d_a_path_is_as_deep_as_the_character() {
    let mut person = person(Shape::Capsule, 0.0, 0.0);
    person.position[2] = 3.0;
    let level = scene(Space::Flat, vec![floor(), person]);
    assert_eq!(path(&level, to(5.0, 0.0, 0.0)).points[0].z, 3.0);
}

#[test]
fn a_character_that_the_rules_removed_has_no_path() {
    fn remove(world: &mut World<()>) {
        world.bodies.remove("person");
        assert_eq!(world.find_path("person", to(1.0, 0.0, 0.0)), None);
    }
    let level = scene(Space::Full, vec![floor(), person(Shape::Capsule, 0.0, 0.0)]);
    play(&level, 1, remove, |_| ());
}

#[test]
fn a_path_goes_over_ground_made_of_heights() {
    let (heights, size) = (hills(), [128.0, 6.0, 128.0]);
    let high = |x: f32, z: f32| height(&heights, size, Vec3::new(x, 0.0, z));
    let person = person(Shape::Capsule, -8.0, high(-8.0, 0.0) + 0.02);
    let level = with_land(heights.clone(), size, vec![person]);
    let path = path(&level, to(6.0, high(6.0, 5.0), 5.0));
    assert!(path.arrives, "{path:?}");
    assert!(left_after(&level, &path, 8) < 0.3);
}

#[test]
fn a_path_goes_under_and_along_a_platform() {
    for space in SPACES {
        // Two metres over the floor, which is at -1.
        for (feet, name) in [(-1.0, "under"), (1.0, "along")] {
            let mut level = tiled(space, rows(&PLATFORM), fixed(), Vec::new());
            level.entities.push(person(Shape::Capsule, -1.0, feet + 0.005));
            let path = path(&level, to(1.0, feet, 0.0));
            assert!(path.arrives, "{space:?} {name} {path:?}");
            assert!(left_after(&level, &path, 4) < 0.1, "{space:?} {name}");
        }
    }
}
