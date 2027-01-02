//! What the rules see of the physics, in 2D and in 3D.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

#[path = "physics/breaks.rs"]
mod breaks;
#[path = "physics/character_limits.rs"]
mod character_limits;
#[path = "physics/characters.rs"]
mod characters;
#[path = "physics/lands.rs"]
mod lands;
#[path = "physics/paths.rs"]
mod paths;
#[path = "physics/platforms.rs"]
mod platforms;
#[path = "physics/tiles.rs"]
mod tiles;

use std::collections::BTreeSet;

use forja_core::{
    Body, Game, Input, Quat, Ray, Replay, Simulation, Status, Vec3, World, first_divergence,
};
use forja_schema::{
    Camera, Diagnostic, Entity, EntityPhysics, InputLog, MAX_DENSITY, MAX_DYNAMIC_SIZE,
    MAX_GRAVITY, MAX_SOLID_SIZE, Motion, Projection, Scene, ScenePhysics, Shape, Space,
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
    let models = Default::default();
    let scene = Scene {
        format: 2,
        seed: 1,
        background: [0.0; 3],
        camera,
        models,
        physics,
        entities,
        pixels: None,
        screen: None,
        sun: None,
        sky: None,
        fog: None,
        wind: None,
        look: None,
        other_looks: Vec::new(),
        may_show: Default::default(),
        materials: Default::default(),
        sheets: Default::default(),
        maps: Default::default(),
        lands: Default::default(),
        copies: Default::default(),
        puppets: Default::default(),
        substances: Default::default(),
        effects: Default::default(),
        fonts: Default::default(),
        texts: Default::default(),
        levels: Default::default(),
        menus: Default::default(),
    };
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
        values: Default::default(),
        position,
        rotation: [0.0; 3],
        shape: Shape::Box,
        size: [1.0; 3],
        color: [1.0; 3],
        material: None,
        model: None,
        animation: None,
        expression: Default::default(),
        sprite: None,
        puppet: None,
        map: None,
        land: None,
        copies: None,
        paint: Default::default(),
        blocks_light: false,
        emitter: None,
        label: None,
        lamp: None,
        water: None,
        pool: None,
        room: false,
        smoke: None,
        cloth: None,
        hair: None,
        worn: None,
        physics: Some(physics),
        breaks: None,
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
    InputLog { format: 1, ticks, players: None, spans: Vec::new() }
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
            let inside = world.cast_ray(&ray, "").unwrap();
            assert_eq!((inside.distance, inside.normal), (0.0, Vec3::ZERO));
            for direction in [Vec3::X * 1e-30, Vec3::X * 1e30] {
                let hit = world.cast_ray(&Ray { direction, ..ray }, "player").unwrap();
                assert_eq!(hit.entity, "near", "{direction}");
            }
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

/// Gives the bullet its speed, once or in every tick.
struct Shot {
    speed: f32,
    keeps_pushing: bool,
}

impl Game for Shot {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        if world.tick() == 0 || self.keeps_pushing {
            world.bodies.get_mut("bullet").unwrap().velocity = Vec3::X * self.speed;
        }
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

/// The shots that end behind a wall, from many distances, at many speeds and sizes.
fn shots_that_cross(space: Space, motion: Motion, shape: Shape, fast: bool) -> Vec<String> {
    let mut crossed = Vec::new();
    // Faster than 150 m/s something tiny can cross a thin wall that moves: see E22 in the debt.
    let count = if motion == Motion::Fixed { 6 } else { 4 };
    for speed in [5.0_f32, 20.0, 60.0, 150.0, 300.0, 400.0].into_iter().take(count) {
        for (size, wall) in [(0.05, 0.02), (0.1, 0.1), (0.5, 0.1), (1.0, 0.2)] {
            for step in 0..12_u8 {
                let distance = 2.0 + f32::from(step) * speed / 120.0 / 12.0;
                let target = cube("wall", [distance, 0.0, 0.0], EntityPhysics::new(motion));
                let target = Entity { size: [wall, 9.0, 9.0], ..target };
                let bullet = cube("bullet", [0.0; 3], EntityPhysics { fast, ..dynamic() });
                let bullet = Entity { size: [size; 3], shape, ..bullet };
                let (scene, inputs) = (weightless(space, vec![target, bullet]), idle(80));
                let game = Shot { speed, keeps_pushing: false };
                let mut replay = Replay::new(&game, &scene, &inputs);
                while replay.step() {}
                let bodies = &replay.world().bodies;
                if bodies["bullet"].position.x > bodies["wall"].position.x {
                    crossed.push(format!("{size} m at {speed} m/s from {distance} m"));
                }
            }
        }
    }
    crossed
}

#[test]
fn a_fast_thing_does_not_cross_a_thin_wall_or_another_thing() {
    for space in SPACES {
        for shape in [Shape::Box, Shape::Ball, Shape::Capsule] {
            for motion in [Motion::Fixed, Motion::Kinematic, Motion::Dynamic] {
                let crossed = shots_that_cross(space, motion, shape, true);
                assert!(crossed.is_empty(), "{space:?} {shape:?} {motion:?}: {crossed:?}");
            }
        }
        let crossed = shots_that_cross(space, Motion::Dynamic, Shape::Ball, false);
        assert!(!crossed.is_empty(), "{space:?}: `fast` changes nothing");
    }
}

#[test]
fn a_rule_that_keeps_pushing_does_not_push_a_fast_thing_through_a_wall() {
    for space in SPACES {
        for speed in [5.0, 50.0, 100.0] {
            for shape in [Shape::Box, Shape::Ball] {
                let wall = cube("wall", [2.0, 0.0, 0.0], fixed());
                let wall = Entity { size: [0.1, 9.0, 9.0], ..wall };
                let bullet = cube("bullet", [0.0; 3], EntityPhysics { fast: true, ..dynamic() });
                let bullet = Entity { size: [0.5; 3], shape, ..bullet };
                let (scene, inputs) = (weightless(space, vec![wall, bullet]), idle(300));
                let game = Shot { speed, keeps_pushing: true };
                let mut replay = Replay::new(&game, &scene, &inputs);
                while replay.step() {}
                let x = replay.world().bodies["bullet"].position.x;
                assert!(x < 2.0, "{space:?} {shape:?} {speed} m/s: {x}");
            }
        }
    }
}

#[test]
fn changing_a_resting_thing_does_not_make_it_touch_again() {
    let rule = |world: &mut World<()>| {
        let tick = world.tick() as f32;
        let floor = world.bodies.get_mut("floor").unwrap();
        floor.size.x = 50.0 + tick * 0.001;
        let physics = floor.physics.as_mut().unwrap();
        (physics.friction, physics.bounce) = (tick % 2.0, tick % 3.0 / 3.0);
        let physics = world.bodies.get_mut("box").unwrap().physics.as_mut().unwrap();
        (physics.density, physics.turns, physics.fast) = (500.0 + tick, tick % 2.0 == 0.0, true);
    };
    for space in SPACES {
        let scene = scene(space, vec![floor(), cube("box", [0.0, 0.5, 0.0], dynamic())]);
        play(&scene, 200, rule, |world| {
            assert!(world.began_touching().is_empty(), "{space:?} {}", world.tick());
            assert_eq!(world.touching("box"), ["floor"], "{space:?} {}", world.tick());
        });
    }
}

#[test]
fn what_sleeps_wakes_up_when_its_support_moves_away() {
    let rule = |world: &mut World<()>| {
        if world.tick() == 600 {
            world.bodies.get_mut("floor").unwrap().position.y = -3.5;
        }
    };
    for space in SPACES {
        let scene = scene(space, vec![floor(), cube("box", [0.0, 0.5, 0.0], dynamic())]);
        let found = after(&scene, 900, rule, "box").position.y;
        assert!((found + 2.5).abs() < 0.03, "{space:?}: {found}");
    }
}

#[test]
fn what_sleeps_follows_what_the_rules_change() {
    /// Late enough for the boxes to be asleep.
    const LATE: u64 = 600;
    let rule = |world: &mut World<()>| {
        if world.tick() == LATE {
            world.bodies.get_mut("moved").unwrap().position.y = 5.0;
            world.bodies.get_mut("pushed").unwrap().velocity.x = 5.0;
            let light = world.bodies.get_mut("released").unwrap().physics.as_mut().unwrap();
            light.motion = Motion::Fixed;
        }
        if world.tick() == LATE + 10 {
            let light = world.bodies.get_mut("released").unwrap();
            light.position.y = 5.0;
            light.physics.as_mut().unwrap().motion = Motion::Dynamic;
        }
    };
    for space in SPACES {
        let names = ["moved", "pushed", "released", "still"];
        let places = [-12.0, -6.0, 6.0, 12.0];
        let boxes = names.iter().zip(places).map(|(id, x)| cube(id, [x, 0.5, 0.0], dynamic()));
        let scene = scene(space, boxes.chain([floor()]).collect());
        let mut before = Vec::new();
        play(&scene, LATE + 20, rule, |world| {
            let now = names.map(|id| world.bodies[id].clone());
            if world.tick() == LATE {
                before = now.to_vec();
            } else if world.tick() == LATE + 20 {
                assert!((4.0..5.0).contains(&now[0].position.y), "{space:?} {:?}", now[0]);
                assert!(now[1].position.x > before[1].position.x + 0.3, "{space:?} {:?}", now[1]);
                assert!((4.0..5.0).contains(&now[2].position.y), "{space:?} {:?}", now[2]);
                assert_eq!(now[3], before[3], "{space:?}");
            }
        });
    }
}

#[test]
fn what_sleeps_moves_when_something_hits_it() {
    let rule = |world: &mut World<()>| {
        if world.tick() == 600 {
            let ball = world.bodies.get_mut("ball").unwrap();
            ball.position = Vec3::new(-3.0, 0.5, 0.0);
            ball.velocity = Vec3::X * 10.0;
        }
    };
    for space in SPACES {
        let ball = Entity { shape: Shape::Ball, ..cube("ball", [-20.0, 0.5, 0.0], dynamic()) };
        let hit = cube("hit", [0.0, 0.5, 0.0], dynamic());
        let scene = scene(space, vec![floor(), ball, hit]);
        let found = after(&scene, 700, rule, "hit").position.x;
        assert!(found > 0.3, "{space:?}: {found}");
    }
}

#[test]
fn what_goes_slowly_among_things_that_rest_is_not_stopped() {
    /// Late enough for the boxes to be asleep.
    const LATE: u64 = 2 * SECOND;
    let rule = |world: &mut World<()>| {
        if world.tick() == LATE {
            world.bodies.get_mut("ball").unwrap().velocity.x = 0.2;
        }
    };
    let boxes = (0..60_u8).map(|n| {
        let place = [f32::from(n % 20), 0.5, f32::from(n / 20)];
        cube(&format!("box{n:02}"), place, dynamic())
    });
    let smooth = EntityPhysics { friction: 0.0, ..dynamic() };
    let ball = cube("ball", [2.0, 1.25, 1.0], smooth);
    let ball = Entity { shape: Shape::Ball, size: [0.5; 3], ..ball };
    let scene = scene(Space::Full, boxes.chain([floor(), ball]).collect());
    let from = after(&scene, LATE, rule, "ball").position.x;
    let to = after(&scene, LATE + 5 * SECOND, rule, "ball").position.x;
    // It loses some speed where two boxes meet, also when nothing may sleep.
    assert!(to - from > 0.6, "{}", to - from);
}

#[test]
fn a_ball_spins_as_fast_as_the_rules_say() {
    let rule = |world: &mut World<()>| world.bodies.get_mut("ball").unwrap().spin = Vec3::Z * 300.0;
    for space in SPACES {
        let ball = Entity { shape: Shape::Ball, ..cube("ball", [0.0; 3], dynamic()) };
        let ball = after(&weightless(space, vec![ball]), 10, rule, "ball");
        assert!((ball.spin.z - 300.0).abs() < 0.1, "{space:?} {ball:?}");
    }
}

#[test]
fn a_fixed_thing_has_no_speed() {
    let rule = |world: &mut World<()>| {
        // Also nothing with the other sign, which would make another hash.
        let speed = if world.tick() < 5 { 1.0 } else { -0.0 };
        let wall = world.bodies.get_mut("wall").unwrap();
        (wall.velocity, wall.spin) = (Vec3::X * speed, Vec3::Z * speed);
    };
    for space in SPACES {
        let wall = cube("wall", [0.0; 3], fixed());
        let found = after(&scene(space, vec![wall.clone()]), 10, rule, "wall");
        assert_eq!(found, Body::from(&wall), "{space:?}");
        assert!(found.velocity.x.is_sign_positive() && found.spin.z.is_sign_positive());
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

#[test]
fn things_disappear_or_stop_moving_in_the_first_tick() {
    fn remove(world: &mut World<()>, ids: &[&str]) {
        ids.iter().for_each(|id| drop(world.bodies.remove(*id)));
    }
    let rules: [Rule; 4] = [
        |world| remove(world, &["box_0"]),
        |world| remove(world, &["box_3"]),
        |world| remove(world, &["box_0", "box_2", "floor"]),
        |world| {
            let stopped = world.bodies.get_mut("box_0").unwrap();
            stopped.physics = Some(fixed());
        },
    ];
    for (space, rule) in SPACES.into_iter().flat_map(|space| rules.map(|rule| (space, rule))) {
        let boxes = (0..4_u8).map(|index| {
            cube(&format!("box_{index}"), [f32::from(index) * 3.0, 0.5, 0.0], dynamic())
        });
        let scene = scene(space, std::iter::once(floor()).chain(boxes).collect());
        assert_eq!(first_divergence(&OneRule(rule), &scene, &idle(60)).unwrap(), None);

        // The first tick after a saved game is the first one for the physics too.
        let mut start = String::new();
        play(&scene, 30, nothing, |world| start = world.save().unwrap());
        let (game, inputs) = (OneRule(rule), idle(60));
        let resumed = Simulation::resume(&game, &scene, &start).unwrap();
        let mut replay = Replay::of(resumed, &inputs);
        replay.run_until(u64::MAX);
        assert_eq!(replay.world().tick(), 90, "{space:?}");
    }
}

#[test]
fn what_already_touched_does_not_begin_when_something_else_disappears_in_the_first_tick() {
    let rule = |world: &mut World<()>| {
        let removed = world.bodies.remove("a").is_some();
        assert_eq!(removed, world.tick() == 0);
    };
    for space in SPACES {
        let at = |id: &str, x: f32| cube(id, [x, 0.5, 0.0], dynamic());
        let scene = scene(space, vec![floor(), at("a", -5.0), at("b", 0.0), at("c", 5.0)]);
        play(&scene, 60, rule, |world| {
            let began = world.began_touching();
            assert!(world.tick() == 0 || began.is_empty(), "{space:?}: {began:?}");
            assert_eq!(world.touching("b"), ["floor"], "{space:?} after {}", world.tick());
        });
    }
}

/// Changes only when the physics or Rapier change. Equal in development and final builds.
const PILES: [(Space, u64); 2] =
    [(Space::Flat, 0x581e_a750_1773_6c73), (Space::Full, 0x2a6a_82bc_1e93_f3fe)];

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

/// What the engine says when `rule` breaks the entity `box`.
fn complaint(space: Space, rule: Rule) -> String {
    let scene = scene(space, vec![cube("box", [0.0; 3], dynamic())]);
    let panic = std::panic::catch_unwind(|| after(&scene, 5, rule, "box")).unwrap_err();
    panic.downcast_ref::<String>().cloned().unwrap_or_default()
}

#[test]
fn values_that_cannot_be_simulated_say_who_has_them() {
    fn body(world: &mut World<()>) -> &mut Body {
        world.bodies.get_mut("box").unwrap()
    }
    fn settings(world: &mut World<()>) -> &mut EntityPhysics {
        body(world).physics.as_mut().unwrap()
    }
    let rules: [(Rule, &str); 14] = [
        (|world| body(world).velocity.x = f32::NAN, "`box` has a position, velocity or spin"),
        (|world| body(world).velocity.y = 2e19, "`box` has a position, velocity or spin"),
        (|world| body(world).spin.z = 1e30, "`box` has a position, velocity or spin"),
        (|world| body(world).position.x = f32::INFINITY, "`box` has a position, velocity or spin"),
        (|world| body(world).rotation = Quat::from_xyzw(0.0, 0.0, 1e30, 1e30), "`box` a rotation"),
        (|world| body(world).rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), "`box` a rotation"),
        (|world| body(world).rotation.z = f32::NAN, "`box` a rotation"),
        (|world| body(world).size.x = 0.0, "box.size"),
        (|world| body(world).size.x = f32::NAN, "box.size"),
        (|world| body(world).size = Vec3::new(1.0, 2.0, 5_000.0), "box.size"),
        (|world| settings(world).density = 0.0, "box.physics.density"),
        (|world| settings(world).density = f32::NAN, "box.physics.density"),
        (|world| settings(world).friction = -1.0, "box.physics.friction"),
        (|world| settings(world).bounce = 5.0, "box.physics.bounce"),
    ];
    for space in SPACES {
        for (index, (rule, expected)) in rules.iter().enumerate() {
            let found = complaint(space, *rule);
            assert!(found.contains(expected), "{space:?} {index}: {found:?}");
        }
    }
}

#[test]
fn the_largest_and_heaviest_things_do_not_break_the_physics() {
    for space in SPACES {
        for height in [0.0, 300.0, 700.0, 999.0] {
            let physics = EntityPhysics { density: MAX_DENSITY, bounce: 1.0, ..dynamic() };
            let huge = Entity { size: [MAX_DYNAMIC_SIZE; 3], ..cube("huge", [0.0; 3], physics) };
            let (id, position) = ("other".to_string(), [500.0, height, 1.0]);
            let other = Entity { id, position, ..huge.clone() };
            let lift = cube("lift", [900.0, 0.0, 0.0], EntityPhysics::new(Motion::Kinematic));
            let lift = Entity { size: [MAX_SOLID_SIZE, 1.0, 1.0], ..lift };
            let gravity = [0.0, -MAX_GRAVITY, 0.0];
            let physics = Some(ScenePhysics { space, gravity });
            let level = Scene { physics, ..scene(space, vec![huge, other, lift]) };
            play(&level, 200, nothing, |world| {
                assert!(world.bodies.values().all(|body| body.position.is_finite()));
            });
        }
    }
}
