//! What the rules see of the physics, in 2D and in 3D.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeSet;

use forja_core::{Body, Game, Input, Quat, Ray, Replay, Status, Vec3, World, first_divergence};
use forja_schema::{
    Camera, Diagnostic, Entity, EntityPhysics, InputLog, Motion, Projection, Scene, ScenePhysics,
    Shape, Space,
};

const SPACES: [Space; 2] = [Space::Flat, Space::Full];
const SECOND: u64 = 120;

type Rule = fn(&mut World<()>);

/// Runs one rule every tick.
struct OneRule(Rule);

impl Game for OneRule {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        (self.0)(world);
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

fn nothing(_: &mut World<()>) {}

fn scene(space: Space, entities: Vec<Entity>) -> Scene {
    let projection = Projection::Orthographic { height: 1.0 };
    let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
    let physics = Some(ScenePhysics { space, gravity: [0.0, -10.0, 0.0] });
    let scene = Scene { format: 1, seed: 1, background: [0.0; 3], camera, physics, entities };
    assert_eq!(scene.validate(), []);
    scene
}

fn weightless(space: Space, entities: Vec<Entity>) -> Scene {
    let physics = Some(ScenePhysics { space, gravity: [0.0; 3] });
    Scene { physics, ..scene(space, entities) }
}

fn cube(id: &str, position: [f32; 3], physics: EntityPhysics) -> Entity {
    Entity {
        id: id.to_string(),
        tags: BTreeSet::new(),
        position,
        rotation: [0.0; 3],
        shape: Shape::Box,
        size: [1.0; 3],
        color: [1.0; 3],
        physics: Some(physics),
    }
}

fn fixed() -> EntityPhysics {
    EntityPhysics::new(Motion::Fixed)
}

fn dynamic() -> EntityPhysics {
    EntityPhysics::new(Motion::Dynamic)
}

/// Its top is at a height of 0.
fn floor() -> Entity {
    Entity { size: [50.0, 1.0, 50.0], ..cube("floor", [0.0, -0.5, 0.0], fixed()) }
}

fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, spans: Vec::new() }
}

/// Plays `ticks` and hands over the world after each one.
fn play(scene: &Scene, ticks: u64, rule: Rule, mut see: impl FnMut(&World<()>)) {
    let (game, inputs) = (OneRule(rule), idle(ticks));
    let mut replay = Replay::new(&game, scene, &inputs);
    while replay.step() {
        see(replay.world());
    }
}

/// The entity `id` after `ticks`.
fn after(scene: &Scene, ticks: u64, rule: Rule, id: &str) -> Body {
    let mut found = None;
    play(scene, ticks, rule, |world| found = world.bodies.get(id).cloned());
    found.unwrap()
}

/// What the world answers before the first tick.
fn at_the_start(scene: &Scene, see: impl FnOnce(&World<()>)) {
    let (game, inputs) = (OneRule(nothing), idle(1));
    see(Replay::new(&game, scene, &inputs).world());
}

#[test]
fn falls_as_fast_as_gravity_says_and_rests_on_the_floor() {
    for space in SPACES {
        let scene = scene(space, vec![floor(), cube("box", [0.0, 5.5, 3.0], dynamic())]);
        let falling = after(&scene, SECOND / 2, nothing, "box");
        assert!((falling.velocity.y + 5.0).abs() < 0.01, "{space:?} {falling:?}");
        assert!((falling.position.y - 4.25).abs() < 0.05, "{space:?} {falling:?}");
        let resting = after(&scene, 5 * SECOND, nothing, "box");
        assert!(resting.position.distance(Vec3::new(0.0, 0.5, 3.0)) < 0.02, "{resting:?}");
        assert!(resting.velocity.length() < 0.01, "{space:?} {resting:?}");
    }
}

#[test]
fn every_shape_rests_at_its_own_height() {
    let shapes = [
        (Shape::Box, [1.0, 2.0, 1.0], 1.0),
        (Shape::Ball, [3.0; 3], 1.5),
        (Shape::Capsule, [1.0, 3.0, 1.0], 1.5),
    ];
    for space in SPACES {
        for (shape, size, height) in shapes {
            let upright = EntityPhysics { turns: false, ..dynamic() };
            let item = cube("item", [0.0, height + 0.3, 0.0], upright);
            let item = Entity { shape, size, ..item };
            let resting = after(&scene(space, vec![floor(), item]), 3 * SECOND, nothing, "item");
            assert!((resting.position.y - height).abs() < 0.02, "{space:?} {shape:?} {resting:?}");
        }
    }
}

#[test]
fn the_rules_move_things_with_plain_fields() {
    fn push(world: &mut World<()>) {
        world.bodies.get_mut("box").unwrap().velocity = Vec3::X;
    }
    fn spin(world: &mut World<()>) {
        world.bodies.get_mut("box").unwrap().spin = Vec3::Z;
    }
    fn put(world: &mut World<()>) {
        let body = world.bodies.get_mut("box").unwrap();
        body.position = Vec3::new(7.0, 8.0, 9.0);
        body.rotation = Quat::from_rotation_z(1.0);
    }
    let turned = Quat::from_rotation_z(1.0);
    for space in SPACES {
        let level = weightless(space, vec![cube("box", [0.0; 3], dynamic())]);
        let pushed = after(&level, SECOND, push, "box");
        assert!((pushed.position.x - 1.0).abs() < 0.01, "{space:?} {pushed:?}");
        let spun = after(&level, SECOND, spin, "box");
        assert!(spun.rotation.dot(turned) > 0.9999, "{space:?} {spun:?}");
        let put = after(&level, 2, put, "box");
        assert!(put.position.distance(Vec3::new(7.0, 8.0, 9.0)) < 1e-5, "{space:?} {put:?}");
        assert!(put.rotation.dot(turned) > 0.99999, "{space:?} {put:?}");
    }
}

#[test]
fn keeps_every_turn_around_z() {
    for degrees in [-360.0, -190.0, -180.0, -90.0, -1.0, 0.0, 30.0, 179.0, 180.0, 270.0, 359.0] {
        let expected = Quat::from_rotation_z(f32::to_radians(degrees));
        for space in SPACES {
            let entity = cube("box", [0.0; 3], fixed());
            let entity = Entity { rotation: [0.0, 0.0, degrees], ..entity };
            let found = after(&scene(space, vec![entity]), 1, nothing, "box").rotation;
            assert!(found.dot(expected).abs() > 0.99999, "{space:?} {degrees}: {found}");
        }
    }
}

#[test]
fn a_heavy_box_pushes_a_light_one() {
    let rule = |world: &mut World<()>| world.bodies.get_mut("heavy").unwrap().velocity.x = 2.0;
    for space in SPACES {
        let (heavy, light) = (10_000.0, 10.0);
        let heavy = cube("heavy", [0.0, 0.5, 0.0], EntityPhysics { density: heavy, ..dynamic() });
        let light = cube("light", [1.5, 0.5, 0.0], EntityPhysics { density: light, ..dynamic() });
        let scene = scene(space, vec![floor(), heavy, light]);
        assert!(after(&scene, SECOND, rule, "light").position.x > 2.5, "{space:?}");
    }
}

#[test]
fn only_what_turns_falls_over() {
    for space in SPACES {
        for turns in [true, false] {
            let tilted = cube("box", [0.0, 2.0, 0.0], EntityPhysics { turns, ..dynamic() });
            let tilted = Entity { rotation: [0.0, 0.0, 30.0], ..tilted };
            let start = Body::from(&tilted).rotation;
            let end = after(&scene(space, vec![floor(), tilted]), 3 * SECOND, nothing, "box");
            assert_eq!(end.rotation.dot(start) < 0.999, turns, "{space:?} {end:?}");
        }
    }
}

#[test]
fn bounce_uses_the_highest_of_the_two() {
    for space in SPACES {
        let height_of_the_bounce = |bounce| {
            let ball = cube("ball", [0.0, 3.0, 0.0], EntityPhysics { bounce, ..dynamic() });
            let ball = Entity { shape: Shape::Ball, ..ball };
            let (mut has_hit, mut highest) = (false, 0.0_f32);
            play(&scene(space, vec![floor(), ball]), 2 * SECOND, nothing, |world| {
                has_hit |= !world.began_touching().is_empty();
                if has_hit {
                    highest = highest.max(world.bodies["ball"].position.y);
                }
            });
            highest
        };
        assert!(height_of_the_bounce(0.0) < 0.6, "{space:?}");
        assert!(height_of_the_bounce(1.0) > 2.7, "{space:?}");
    }
}

#[test]
fn sensors_notice_without_stopping_whatever_moves() {
    let rule = |world: &mut World<()>| {
        world.bodies.get_mut("player").unwrap().velocity = Vec3::X * 3.0;
    };
    for space in SPACES {
        for motion in [Motion::Dynamic, Motion::Kinematic] {
            let coin = cube("coin", [3.0, 0.0, 0.0], EntityPhysics { sensor: true, ..fixed() });
            let player = cube("player", [0.0; 3], EntityPhysics::new(motion));
            let (mut ticks, mut began) = (0, Vec::new());
            play(&weightless(space, vec![coin, player]), 2 * SECOND, rule, |world| {
                ticks += usize::from(world.touching("player") == ["coin"]);
                assert_eq!(world.touching("player").is_empty(), world.touching("coin").is_empty());
                began.extend_from_slice(world.began_touching());
            });
            assert_eq!(began, [("coin".to_string(), "player".to_string())], "{space:?} {motion:?}");
            assert!((78..=84).contains(&ticks), "2 m at 3 m/s: {ticks} {space:?} {motion:?}");
        }
    }
}

#[test]
fn what_touches_is_known_before_the_first_tick() {
    for space in SPACES {
        let scene = scene(space, vec![floor(), cube("box", [0.0, 0.5, 0.0], dynamic())]);
        at_the_start(&scene, |world| {
            assert_eq!(world.touching("box"), ["floor"], "{space:?}");
            assert_eq!(world.began_touching(), [("box".to_string(), "floor".to_string())]);
            assert_eq!(world.bodies["box"].position, Vec3::new(0.0, 0.5, 0.0));
            let down = Ray { from: Vec3::Y * 9.0, direction: Vec3::NEG_Y, length: 100.0 };
            assert_eq!(world.cast_ray(&down, "").unwrap().entity, "box");
        });
    }
}

#[test]
fn rays_find_the_first_solid_thing() {
    for space in SPACES {
        let ghost = cube("ghost", [1.5, 0.0, 0.0], EntityPhysics { sensor: true, ..dynamic() });
        let near = cube("near", [3.0, 0.0, 0.0], dynamic());
        let far = cube("far", [6.0, 0.0, 0.0], dynamic());
        let scene = scene(space, vec![cube("player", [0.0; 3], dynamic()), ghost, near, far]);
        at_the_start(&scene, |world| {
            let ray = Ray { from: Vec3::ZERO, direction: Vec3::X * 0.1, length: 2.6 };
            let hit = world.cast_ray(&ray, "player").unwrap();
            assert_eq!(hit.entity, "near");
            assert!((hit.distance - 2.5).abs() < 1e-4, "{hit:?}");
            assert!(hit.normal.distance(Vec3::NEG_X) < 1e-4, "{hit:?}");
            assert_eq!(world.cast_ray(&ray, "").unwrap().distance, 0.0);
            assert_eq!(world.cast_ray(&Ray { length: 2.4, ..ray }, "player"), None);
            let endless = Ray { length: f32::INFINITY, ..ray };
            assert_eq!(world.cast_ray(&endless, "player").unwrap().entity, "near");
            for broken in [
                Ray { direction: Vec3::ZERO, ..ray },
                Ray { direction: Vec3::NAN, ..ray },
                Ray { from: Vec3::INFINITY, ..ray },
                Ray { length: f32::NAN, ..ray },
                Ray { length: -1.0, ..ray },
            ] {
                assert_eq!(world.cast_ray(&broken, "player"), None, "{broken:?}");
            }
        });
    }
}

#[test]
fn a_kinematic_lift_carries_and_nothing_stops_it() {
    let rule = |world: &mut World<()>| world.bodies.get_mut("lift").unwrap().velocity = Vec3::Y;
    for space in SPACES {
        let lift = cube("lift", [0.0; 3], EntityPhysics::new(Motion::Kinematic));
        let scene = scene(space, vec![lift, cube("box", [0.0, 1.0, 0.0], dynamic())]);
        let lift = after(&scene, 2 * SECOND, rule, "lift");
        assert!((lift.position.y - 2.0).abs() < 0.01, "{space:?} {lift:?}");
        let carried = after(&scene, 2 * SECOND, rule, "box");
        assert!((carried.position.y - 3.0).abs() < 0.05, "{space:?} {carried:?}");
    }
}

#[test]
fn a_fast_thing_never_crosses_a_thin_wall_or_another_thing() {
    let rule = |world: &mut World<()>| {
        if world.tick() == 0 {
            world.bodies.get_mut("bullet").unwrap().velocity = Vec3::X * 300.0;
        }
    };
    for space in SPACES {
        for (motion, fast, crosses) in [
            (Motion::Fixed, true, false),
            (Motion::Dynamic, true, false),
            (Motion::Dynamic, false, true),
        ] {
            let wall = cube("wall", [6.0, 0.0, 0.0], EntityPhysics::new(motion));
            let wall = Entity { size: [0.02, 4.0, 4.0], ..wall };
            let bullet = cube("bullet", [0.0; 3], EntityPhysics { fast, ..dynamic() });
            let bullet = Entity { size: [0.1; 3], shape: Shape::Ball, ..bullet };
            let mut has_hit = false;
            play(&weightless(space, vec![wall, bullet]), 10, rule, |world| {
                has_hit |= !world.began_touching().is_empty();
            });
            assert_eq!(!has_hit, crosses, "{space:?} {motion:?} fast: {fast}");
        }
    }
}

#[test]
fn things_appear_change_and_disappear_during_the_game() {
    let rule = |world: &mut World<()>| match world.tick() {
        // Late enough for the box to be asleep.
        600 => {
            world.bodies.remove("floor");
            assert!(world.touching("box").is_empty(), "the removed floor still answers");
            let down = Ray { from: Vec3::Y * 5.0, direction: Vec3::NEG_Y, length: 100.0 };
            assert_eq!(world.cast_ray(&down, "box"), None);
            let (position, physics) = (Vec3::NEG_Y * 5.0, Some(EntityPhysics::new(Motion::Fixed)));
            let shelf = Body { position, physics, ..Body::default() };
            world.bodies.insert("shelf".to_string(), shelf);
        }
        900 => world.bodies.get_mut("shelf").unwrap().size.y = 1.4,
        _ => {}
    };
    for space in SPACES {
        let scene = scene(space, vec![floor(), cube("box", [0.0, 0.5, 0.0], dynamic())]);
        for (ticks, height) in [(600, 0.5), (900, -4.0), (1_400, -3.8)] {
            let found = after(&scene, ticks, rule, "box").position.y;
            assert!((found - height).abs() < 0.03, "{space:?} {ticks}: {found}");
        }
    }
}

#[test]
fn what_rests_stays_still_to_the_bit_and_wakes_up_when_pushed() {
    let rule = |world: &mut World<()>| {
        if world.tick() == 600 {
            world.bodies.get_mut("box").unwrap().velocity.y = 5.0;
        }
    };
    for space in SPACES {
        let scene = scene(space, vec![floor(), cube("box", [0.0, 0.5, 0.0], dynamic())]);
        let still = after(&scene, 600, nothing, "box");
        assert_eq!(still, after(&scene, 900, nothing, "box"), "{space:?}");
        assert!(after(&scene, 630, rule, "box").position.y > 1.0, "{space:?}");
    }
}

#[test]
fn without_scene_physics_nothing_moves() {
    let rule = |world: &mut World<()>| world.bodies.get_mut("box").unwrap().velocity = Vec3::X;
    let scene = scene(Space::Full, vec![cube("box", [0.0; 3], dynamic())]);
    let body = after(&Scene { physics: None, ..scene }, 60, rule, "box");
    assert_eq!(body.position, Vec3::ZERO);
}

/// Boxes, balls and capsules that fall on each other.
fn pile(space: Space) -> Scene {
    let items = (0..60_u8).map(|index| {
        let shape = [Shape::Box, Shape::Ball, Shape::Capsule][usize::from(index % 3)];
        let (row, column) = (f32::from(index / 6), f32::from(index % 6));
        let position = [column * 0.9 - row * 0.07, 1.0 + row * 1.1, row * 0.05];
        let physics = EntityPhysics { bounce: 0.3, ..dynamic() };
        let item = cube(&format!("item_{index:02}"), position, physics);
        Entity { shape, rotation: [0.0, 0.0, column * 11.0], ..item }
    });
    scene(space, std::iter::once(floor()).chain(items).collect())
}

/// Changes only when the physics or Rapier change. Equal in development and final builds.
const PILES: [(Space, u64); 2] =
    [(Space::Flat, 0x3bba_cf58_9bb7_8076), (Space::Full, 0x9c67_ea28_3cb9_09d1)];

#[test]
fn a_pile_falls_the_same_way_every_time() {
    let rule = |world: &mut World<()>| match world.tick() {
        200 => drop(world.bodies.remove("item_03")),
        300 => world.bodies.get_mut("item_10").unwrap().velocity = Vec3::new(3.0, 9.0, 0.0),
        _ => {}
    };
    for (space, expected) in PILES {
        assert_eq!(first_divergence(&OneRule(rule), &pile(space), &idle(400)).unwrap(), None);
        let mut hash = 0;
        play(&pile(space), 600, rule, |world| {
            if world.tick() == 600 {
                hash = world.hash().unwrap();
            }
        });
        assert_eq!(hash, expected, "{space:?}: {hash:#018x}");
    }
}

#[test]
#[should_panic(expected = "gave `box` a position, rotation, velocity or spin that is not a number")]
fn a_velocity_that_is_not_a_number_says_who_has_it() {
    let scene = scene(Space::Full, vec![cube("box", [0.0; 3], dynamic())]);
    after(&scene, 5, |world| world.bodies.get_mut("box").unwrap().velocity.x = f32::NAN, "box");
}

#[test]
#[should_panic(expected = "gave `box` the size")]
fn a_size_that_cannot_collide_says_who_has_it() {
    let scene = scene(Space::Flat, vec![cube("box", [0.0; 3], dynamic())]);
    after(&scene, 5, |world| world.bodies.get_mut("box").unwrap().size.x = 0.0, "box");
}
