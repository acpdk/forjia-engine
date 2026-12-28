//! Characters in hard places: steep slopes, corners, ceilings, crowds and things that crush them.

use forja_core::{Body, Quat, Replay, Simulation, Vec3, World};
use forja_schema::{Character, Entity, EntityPhysics, Motion, Scene, ScenePhysics, Shape, Space};

use super::characters::{SHAPES, block, body, end, person, ramp, rise, stairs, walk_right};
use super::{
    OneRule, Rule, SECOND, SPACES, cube, dynamic, fixed, floor, idle, nothing, play, scene,
};

fn climbs(entity: Entity, step: f32, slope: f32) -> Entity {
    let character = Some(Character { step, slope });
    Entity { physics: Some(EntityPhysics { character, ..entity.physics.unwrap() }), ..entity }
}

fn kinematic(id: &str, position: [f32; 3], size: [f32; 3]) -> Entity {
    Entity { size, ..cube(id, position, EntityPhysics::new(Motion::Kinematic)) }
}

/// Fails when the velocity of the person is not the one that it had in the last tick.
fn assert_says_its_speed(level: &Scene, rule: Rule, context: &str) {
    let mut places = Vec::new();
    let mut said = Vec3::ZERO;
    play(level, 4 * SECOND, rule, |world| {
        let body = &world.bodies["person"];
        places.push(body.position);
        said = body.velocity;
    });
    let [.., before, last] = places[..] else { unreachable!() };
    let real = (last.x - before.x) * 120.0;
    assert!((real - said.x).abs() < 0.1, "{context}: goes at {real} and says {}", said.x);
}

#[test]
fn a_character_slides_down_no_faster_than_gravity_allows() {
    // 12 degrees with a limit of 10: it gains 10 * sin(12) = 2.1 metres per second.
    let mut slope = ramp(12.0);
    slope.size[0] = 200.0;
    let height = 80.0 * rise(12.0);
    for shape in SHAPES {
        let person = climbs(person(shape, 80.0, height + 0.1), 0.3, 10.0);
        let level = scene(Space::Full, vec![slope.clone(), person]);
        let (person, _) = end(&level, 2, nothing);
        let speed = person.velocity.length();
        assert!((3.5..4.5).contains(&speed), "{shape:?} {person:?}");
    }
}

#[test]
fn a_character_between_two_steep_slopes_stands() {
    let right = Entity { id: "right".to_string(), ..ramp(55.0) };
    let left = Entity {
        id: "left".to_string(),
        position: [-right.position[0], right.position[1], 0.0],
        rotation: [0.0, 0.0, -55.0],
        ..right.clone()
    };
    for shape in SHAPES {
        let level = scene(Space::Full, vec![left.clone(), right.clone(), person(shape, 0.3, 4.0)]);
        let (rests, ground) = end(&level, 6, nothing);
        assert!(rests.velocity.length() < 1e-3, "{shape:?} {rests:?}");
        assert!(ground.is_some(), "{shape:?}");
        let later = end(&level, 7, nothing).0;
        assert!(rests.position.distance(later.position) < 1e-3, "{shape:?} {later:?}");
    }
}

#[test]
fn a_character_is_still_on_a_slope_against_a_wall() {
    let wall = block("wall", [3.0, -1.0], [4.0, 9.0]);
    for space in SPACES {
        for shape in SHAPES {
            let level = vec![floor(), ramp(8.0), wall.clone(), person(shape, -1.0, 0.0)];
            let mut heights = Vec::new();
            play(&scene(space, level), 4 * SECOND, walk_right, |world| {
                heights.push(world.bodies["person"].position.y);
            });
            let last = &heights[heights.len() - 9..];
            assert!(last.windows(2).all(|two| (two[0] - two[1]).abs() < 1e-3), "{last:?}");
        }
    }
}

#[test]
fn a_stopped_character_says_its_real_speed() {
    let heavy = EntityPhysics { density: 100.0, ..dynamic() };
    let ceiling = block("ceiling", [-9.0, 2.5], [40.0, 3.0]);
    let places = [
        ("behind a crate", vec![floor(), cube("crate", [1.5, 0.5, 0.0], heavy)]),
        ("under a ceiling", vec![floor(), ramp(10.0), ceiling]),
        ("in front of a wall", vec![floor(), block("wall", [2.0, 0.0], [3.0, 9.0])]),
    ];
    for space in SPACES {
        for shape in SHAPES {
            for (name, place) in places.clone() {
                let level = [place, vec![person(shape, -1.0, 0.0)]].concat();
                let context = format!("{space:?} {shape:?} {name}");
                assert_says_its_speed(&scene(space, level), walk_right, &context);
            }
        }
    }
}

#[test]
fn a_character_rides_another_one_whatever_their_names() {
    fn both_right(world: &mut World<()>) {
        for id in ["ape", "zebra"] {
            if let Some(body) = world.bodies.get_mut(id) {
                body.velocity.x = 3.0;
            }
        }
    }
    let ride = |carrier: &str| {
        let size = [3.0, 1.0, 3.0];
        let below = person(Shape::Box, 0.0, 0.0);
        let below = Entity { id: carrier.to_string(), position: [0.0, 0.5, 0.0], size, ..below };
        let above = person(Shape::Box, 0.0, 1.05);
        let wall = block("wall", [2.0, 0.0], [2.5, 1.0]);
        let level = scene(Space::Full, vec![floor(), wall, below, above]);
        end(&level, 2, both_right).0.position
    };
    let (one, other) = (ride("ape"), ride("zebra"));
    assert!(one.distance(other) < 0.05, "{one:?} {other:?}");
}

#[test]
fn what_flies_does_not_move_a_character() {
    fn throw(world: &mut World<()>) {
        if world.tick() == 1 {
            world.bodies.get_mut("rock").unwrap().velocity.x = 60.0;
        }
    }
    let rock = Entity { shape: Shape::Ball, ..cube("rock", [-3.0, 0.5, 0.0], dynamic()) };
    for space in SPACES {
        for shape in SHAPES {
            let level = scene(space, vec![floor(), rock.clone(), person(shape, 0.0, 0.0)]);
            let (person, _) = end(&level, 1, throw);
            assert!(person.position.x.abs() < 0.01, "{space:?} {shape:?} {person:?}");
        }
    }
}

#[test]
fn a_press_and_a_lift_do_not_put_a_character_through_a_wall() {
    fn close(world: &mut World<()>) {
        for (id, axis) in [("lift", Vec3::Y), ("press", Vec3::X)] {
            if let Some(body) = world.bodies.get_mut(id) {
                body.velocity = axis * body.number("speed").unwrap() as f32;
            }
        }
    }
    let at = |speed: f64, mut entity: Entity| {
        entity.values.insert("speed".to_string(), speed.into());
        entity
    };
    for shape in SHAPES {
        for speed in [1.0, 3.0, 10.0] {
            let deepest = |things: [Entity; 3], depth: fn(&Body) -> f32| {
                let level = [things.to_vec(), vec![person(shape, 0.0, 0.0)]].concat();
                let mut deepest = f32::MIN;
                play(&scene(Space::Full, level), 2 * SECOND, close, |world| {
                    deepest = deepest.max(depth(&world.bodies["person"]));
                });
                deepest
            };
            let lift = at(speed, kinematic("lift", [0.0, -0.5, 0.0], [4.0, 1.0, 4.0]));
            let ceiling = block("ceiling", [-9.0, 2.5], [9.0, 2.6]);
            let far = block("far", [50.0, 0.0], [51.0, 1.0]);
            let over = deepest([lift, ceiling, far], |body| body.position.y + 0.9 - 2.5);
            assert!(over <= 0.0, "{shape:?} at {speed}: {over} into the ceiling");
            let press = at(speed, kinematic("press", [-2.0, 1.0, 0.0], [1.0, 1.9, 3.0]));
            let wall = block("wall", [1.0, 0.0], [1.1, 3.0]);
            let over = deepest([floor(), press, wall], |body| body.position.x + 0.3 - 1.0);
            assert!(over <= 0.0, "{shape:?} at {speed}: {over} into the wall");
        }
    }
}

#[test]
fn a_character_climbs_steps_whatever_the_way_of_gravity() {
    fn ahead(world: &mut World<()>) {
        let body = body(world);
        let own = body.rotation.inverse() * body.velocity;
        body.velocity = body.rotation * Vec3::new(3.0, own.y, 0.0);
    }
    for degrees in [45.0_f32, 90.0, 180.0] {
        for shape in SHAPES {
            let turn = Quat::from_rotation_z(degrees.to_radians());
            let step = block("step", [1.0, -1.0], [20.0, 0.2]);
            let mut level = scene(Space::Full, vec![floor(), step, person(shape, 0.0, 0.01)]);
            for entity in &mut level.entities {
                entity.position = (turn * Vec3::from(entity.position)).to_array();
                entity.rotation = [0.0, 0.0, degrees];
            }
            let gravity = (turn * Vec3::new(0.0, -10.0, 0.0)).to_array();
            level.physics = Some(ScenePhysics { space: Space::Full, gravity });
            let went = turn.inverse() * end(&level, 2, ahead).0.position;
            assert!(went.x > 5.9, "{degrees} {shape:?}: {went:?}");
        }
    }
}

#[test]
fn a_character_without_steps_stays_on_a_slope_that_goes_down() {
    for space in SPACES {
        for shape in SHAPES {
            let person = climbs(person(shape, -2.0, 0.0), 0.0, 50.0);
            let top = block("top", [-9.0, -1.0], [0.0, 0.0]);
            let level = scene(space, vec![top, ramp(-40.0), person]);
            let mut airborne = 0;
            play(&level, 2 * SECOND, walk_right, |world| {
                airborne += u32::from(world.ground_under("person").is_none());
            });
            assert_eq!(airborne, 0, "{space:?} {shape:?}");
        }
    }
}

#[test]
fn a_character_climbs_a_slope_of_exactly_its_limit() {
    for space in SPACES {
        for shape in SHAPES {
            let level = scene(space, vec![floor(), ramp(50.0), person(shape, -1.0, 0.0)]);
            let (person, _) = end(&level, 2, walk_right);
            assert!(person.position.x > 4.9, "{space:?} {shape:?} {person:?}");
        }
    }
}

#[test]
fn a_floor_that_turns_keeps_a_character_at_its_distance() {
    fn spin(world: &mut World<()>) {
        world.bodies.get_mut("disc").unwrap().spin.y = 2.0;
    }
    let disc = kinematic("disc", [0.0, -0.5, 0.0], [20.0, 1.0, 20.0]);
    let level = scene(Space::Full, vec![disc, person(Shape::Capsule, 2.0, 0.0)]);
    let place = end(&level, 30, spin).0.position;
    let far = Vec3::new(place.x, 0.0, place.z).length();
    assert!((far - 2.0).abs() < 0.05, "{far}");
}

/// Parry finds no contact between the corners of two boxes whose sides do not face each other.
#[test]
fn a_character_that_falls_fast_does_not_enter_the_corner_of_a_plank() {
    fn fall(world: &mut World<()>) {
        body(world).velocity.y = -30.0;
    }
    for degrees in (5..60_u8).step_by(5) {
        for index in 0..12_u8 {
            let turn = Quat::from_rotation_z(-f32::from(degrees).to_radians());
            // The left corner of the plank is just under the right side of the person.
            let left = Vec3::new(0.28 + f32::from(index % 4) * 0.005, 1.2, 0.0);
            let centre = left - turn * Vec3::new(-0.75, -0.025, 0.0);
            let plank = cube("plank", centre.to_array(), fixed());
            let rotation = [0.0, 0.0, -f32::from(degrees)];
            let plank = Entity { size: [1.5, 0.05, 9.0], rotation, ..plank };
            let height = 4.0 + f32::from(index / 4) * 0.08;
            let level = vec![floor(), plank, person(Shape::Box, 0.0, height)];
            play(&scene(Space::Flat, level), SECOND, fall, |world| {
                let away = left - world.bodies["person"].position;
                let away = (away.x.abs() - 0.3).max(away.y.abs() - 0.9);
                assert!(away >= 0.0, "{degrees} {left} {height}: {away} at {}", world.tick());
            });
        }
    }
}

#[test]
fn a_saved_character_goes_on_to_the_same_bit() {
    let game = OneRule(walk_right);
    for space in SPACES {
        for shape in SHAPES {
            let level = scene(space, [stairs(8, 0.2, 0.3), vec![person(shape, 0.0, 0.5)]].concat());
            let log = idle(300);
            for tick in [1, 20, 77, 150] {
                let mut whole = Replay::new(&game, &level, &log);
                whole.run_until(tick);
                let save = whole.world().save().unwrap();
                whole.run_until(300);
                let resumed = Simulation::resume(&game, &level, &save).unwrap();
                let mut resumed = Replay::of(resumed, &log);
                resumed.run_until(300);
                let bodies = [&whole, &resumed].map(|it| it.world().bodies["person"].clone());
                assert_eq!(bodies[0], bodies[1], "{space:?} {shape:?} {tick}");
            }
        }
    }
}
