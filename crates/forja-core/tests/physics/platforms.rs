//! Platforms of a map, which only stop what comes from above.

use super::tiles::{SHAPES, level, rows, thing};
use super::*;

pub(super) const PLATFORM: [&str; 4] = [".....", ".===.", ".....", "#####"];
/// The top of the platform is there, and the floor 2 metres lower.
const TOP: f32 = 1.0;

fn walker() -> EntityPhysics {
    EntityPhysics::new(Motion::Character)
}

/// Things that fall, and characters.
fn ways() -> [EntityPhysics; 3] {
    let falls = EntityPhysics { turns: false, ..dynamic() };
    [EntityPhysics { fast: true, ..falls.clone() }, falls, walker()]
}

fn feet(body: &Body) -> f32 {
    body.position.y - body.size.y / 2.0
}

/// How much a character leaves under its feet.
fn gap(physics: &EntityPhysics) -> f32 {
    if physics.motion == Motion::Character { 0.005 } else { 0.0 }
}

#[test]
fn what_jumps_from_below_crosses_a_platform_and_stands_on_it() {
    fn jump(world: &mut World<()>) {
        let tick = world.tick();
        let thing = world.bodies.get_mut("thing").unwrap();
        if tick == SECOND {
            thing.velocity.y = 8.0;
        } else if (SECOND..SECOND + 60).contains(&tick) && feet(thing) < TOP {
            let expected = 8.0 - 9.81 * (tick - SECOND) as f32 / SECOND as f32;
            assert!((thing.velocity.y - expected).abs() < 0.1, "{tick}: {}", thing.velocity.y);
        }
        assert!(thing.position.x.abs() < 0.001, "nothing moves it aside: {}", thing.position.x);
    }
    for space in SPACES {
        for shape in SHAPES {
            for physics in ways() {
                let what = format!("{space:?} {shape:?} {physics:?}");
                let gap = gap(&physics);
                let things = vec![thing(shape, 0.8, [0.0, 0.0, 0.0], physics)];
                let level = level(space, rows(&PLATFORM), fixed(), things);
                let before = feet(&after(&level, SECOND, jump, "thing"));
                assert!((before + 1.0 - gap).abs() < 0.005, "{what}: {before}");
                let end = feet(&after(&level, 4 * SECOND, jump, "thing"));
                assert!((end - TOP - gap).abs() < 0.005, "{what}: {end}");
            }
        }
    }
}

#[test]
fn a_jump_that_is_too_low_falls_back_through_the_platform() {
    fn low_jump(world: &mut World<()>) {
        if world.tick() == SECOND {
            // The feet rise 1.6 metres of the 2 there are.
            world.bodies.get_mut("thing").unwrap().velocity.y = 5.6;
        }
    }
    for space in SPACES {
        for shape in SHAPES {
            for physics in ways() {
                let what = format!("{space:?} {shape:?} {physics:?}");
                let things = vec![thing(shape, 0.8, [0.0, 0.0, 0.0], physics)];
                let level = level(space, rows(&PLATFORM), fixed(), things);
                let mut highest = f32::MIN;
                let mut end = 0.0;
                play(&level, 4 * SECOND, low_jump, |world| {
                    end = feet(&world.bodies["thing"]);
                    highest = highest.max(end);
                });
                assert!((0.5..0.7).contains(&highest), "{what}: {highest}");
                assert!((end + 1.0).abs() < 0.01, "{what}: {end}");
            }
        }
    }
}

#[test]
fn nothing_falls_through_a_platform_at_any_speed() {
    for space in SPACES {
        for shape in SHAPES {
            for physics in ways() {
                for speed in [0.0, 3.0, 20.0, 60.0, 150.0, 390.0] {
                    for height in 0..5_u8 {
                        let height = 2.0 + f32::from(height) * 0.37;
                        let what = format!("{space:?} {shape:?} {physics:?} {speed} {height}");
                        let things = vec![thing(shape, 0.8, [0.3, height, 0.0], physics.clone())];
                        let level = level(space, rows(&PLATFORM), fixed(), things);
                        let (game, inputs) = (Fall(speed), idle(SECOND));
                        let mut replay = Replay::new(&game, &level, &inputs);
                        while replay.step() {}
                        let end = feet(&replay.world().bodies["thing"]);
                        assert!((end - TOP - gap(&physics)).abs() < 0.01, "{what}: {end}");
                    }
                }
            }
        }
    }
}

/// Throws `thing` down in the first tick.
struct Fall(f32);

impl Game for Fall {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        if world.tick() == 0 {
            world.bodies.get_mut("thing").unwrap().velocity.y = -self.0;
        }
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

#[test]
fn what_drops_falls_through_and_the_floor_still_stops_it() {
    fn drop_down(world: &mut World<()>) {
        let tick = world.tick();
        let thing = world.bodies.get_mut("thing").unwrap();
        // For a fifth of a second.
        thing.physics.as_mut().unwrap().drops = (SECOND..SECOND + 24).contains(&tick);
        if tick == SECOND {
            assert!(feet(thing) > TOP - 0.01);
        }
    }
    for space in SPACES {
        for shape in SHAPES {
            for physics in ways() {
                let what = format!("{space:?} {shape:?} {physics:?}");
                let things = vec![thing(shape, 0.8, [0.0, 2.0, 0.0], physics)];
                let level = level(space, rows(&PLATFORM), fixed(), things);
                let end = feet(&after(&level, 3 * SECOND, drop_down, "thing"));
                assert!((end + 1.0).abs() < 0.01, "{what}: {end}");
            }
        }
    }
}

#[test]
fn a_platform_does_not_stop_what_goes_along_under_its_top() {
    fn walk(world: &mut World<()>) {
        world.bodies.get_mut("thing").unwrap().velocity.x = 3.0;
    }
    // Its middle is as high as the platform, and the floor goes on.
    let low = rows(&["........", "..===...", "########"]);
    for space in SPACES {
        for shape in SHAPES {
            for physics in ways() {
                let what = format!("{space:?} {shape:?} {physics:?}");
                let things = vec![thing(shape, 1.2, [-3.0, 0.8, 0.0], physics)];
                let level = level(space, low.clone(), fixed(), things);
                let end = after(&level, 2 * SECOND, walk, "thing").position.x;
                assert!((end - 3.0).abs() < 0.2, "{what}: {end}");
            }
        }
    }
}

#[test]
fn nothing_trips_between_platforms_and_solid_tiles() {
    fn slide(world: &mut World<()>) {
        let thing = world.bodies.get_mut("thing").unwrap();
        if thing.physics.as_ref().unwrap().motion == Motion::Character || thing.velocity.x == 0.0 {
            thing.velocity.x = 6.0;
        }
    }
    let ground = rows(&["............", "###==#=#==##"]);
    for space in SPACES {
        for shape in SHAPES {
            for physics in ways() {
                let physics = EntityPhysics { friction: 0.0, ..physics };
                let what = format!("{space:?} {shape:?} {physics:?}");
                let gap = gap(&physics);
                let things = vec![thing(shape, 0.8, [-5.0, 0.41, 0.0], physics)];
                let mut level = level(space, ground.clone(), fixed(), things);
                level.entities[0].physics.as_mut().unwrap().friction = 0.0;
                level.entities[1].position[1] = if shape == Shape::Capsule { 0.81 } else { 0.41 };
                play(&level, 180, slide, |world| {
                    let thing = &world.bodies["thing"];
                    let at = format!("{what} {} {:?}", world.tick(), thing.velocity);
                    assert!((thing.velocity.x - 6.0).abs() < 0.05, "{at}");
                    assert!((feet(thing) - gap).abs() < 0.02, "{at} {}", feet(thing));
                });
            }
        }
    }
}

#[test]
fn a_pile_stays_on_a_platform_and_a_lift_carries_what_it_has() {
    fn lift(world: &mut World<()>) {
        world.bodies.get_mut("level").unwrap().velocity.y = 3.0;
    }
    for space in SPACES {
        let heavy = EntityPhysics { density: 5_000.0, ..dynamic() };
        let mut pile: Vec<Entity> = (0..6_u8)
            .map(|it| Entity {
                id: format!("crate_{it}"),
                ..cube("", [0.0, 1.5 + f32::from(it), 0.0], heavy.clone())
            })
            .collect();
        pile[0].physics.as_mut().unwrap().density = 100.0;
        let still = level(space, rows(&PLATFORM), fixed(), pile);
        let lowest = after(&still, 10 * SECOND, nothing, "crate_0");
        assert!((feet(&lowest) - TOP).abs() < 0.05, "{space:?} {lowest:?}");
        for physics in ways() {
            let kinematic = EntityPhysics::new(Motion::Kinematic);
            let things = vec![thing(Shape::Box, 0.8, [0.0, 1.5, 0.0], physics.clone())];
            let carried = level(space, rows(&["===", "..."]), kinematic, things);
            let (mut top, mut end) = (0.0, 0.0);
            play(&carried, 3 * SECOND, lift, |world| {
                top = world.bodies["level"].position.y + 1.0;
                end = feet(&world.bodies["thing"]);
            });
            assert!(top > 9.0 && (end - top).abs() < 0.03, "{space:?} {physics:?} {end} {top}");
        }
    }
}

#[test]
fn a_ray_only_finds_a_platform_from_above() {
    for space in SPACES {
        let level = level(space, rows(&PLATFORM), fixed(), Vec::new());
        at_the_start(&level, |world| {
            let look = |y: f32, direction: Vec3| {
                let ray = Ray { from: Vec3::new(0.0, y, 0.0), direction, length: 10.0 };
                world.cast_ray(&ray, "").map(|hit| hit.distance)
            };
            assert_eq!(look(3.0, Vec3::NEG_Y), Some(2.0), "{space:?}");
            assert_eq!(look(0.5, Vec3::Y), None, "{space:?}");
            assert_eq!(look(0.5, Vec3::NEG_Y), Some(1.5), "{space:?} the floor");
        });
    }
}

#[test]
fn a_character_stands_on_a_platform_that_the_rules_put_under_it() {
    fn build(world: &mut World<()>) {
        if world.tick() == 30 {
            world.set_tile("level", 2, 2, '=');
        }
        if world.tick() > SECOND {
            assert_eq!(world.ground_under("thing").unwrap().entity, "level");
        }
    }
    for space in SPACES {
        let things = vec![thing(Shape::Capsule, 0.6, [0.0, 1.8, 0.0], walker())];
        let level = level(space, rows(&[".....", ".....", ".....", "....."]), fixed(), things);
        let mut level = level;
        level.maps.get_mut("m").unwrap().platforms = "=".to_string();
        let end = feet(&after(&level, 2 * SECOND, build, "thing"));
        assert!((end - 0.005).abs() < 0.002, "{space:?} {end}");
    }
}
