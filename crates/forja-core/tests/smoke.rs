//! What the rules see of the smoke, with the walls of a real level.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

use forja_core::{Game, Input, Ray, Replay, SmokeHole, Status, Vec3, World, first_divergence};
use forja_schema::{Diagnostic, InputLog, Scene, Smoke, parse_scene};
use serde_json::{Value, json};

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

fn wall(id: &str, position: [f32; 3], size: [f32; 3], motion: &str) -> Value {
    json!({"id": id, "position": position, "size": size, "color": [1, 1, 1],
           "physics": {"motion": motion}})
}

/// Two rooms of 6 x 3 x 6 metres with a thin wall between them at `x` = 0, which has a door of 1.2
/// x 2.2 metres. The smoke comes out in the first one, where `x` is below 0.
fn rooms(door: Option<&str>) -> Scene {
    let mut entities = vec![
        wall("floor", [0.0, -0.1, 0.0], [12.4, 0.2, 6.4], "fixed"),
        wall("roof", [0.0, 3.1, 0.0], [12.4, 0.2, 6.4], "fixed"),
        wall("left", [-6.1, 1.5, 0.0], [0.2, 3.0, 6.4], "fixed"),
        wall("right", [6.1, 1.5, 0.0], [0.2, 3.0, 6.4], "fixed"),
        wall("back", [0.0, 1.5, -3.1], [12.4, 3.0, 0.2], "fixed"),
        wall("front", [0.0, 1.5, 3.1], [12.4, 3.0, 0.2], "fixed"),
        wall("beside", [0.0, 1.5, -1.8], [0.1, 3.0, 2.4], "fixed"),
        wall("beside2", [0.0, 1.5, 1.8], [0.1, 3.0, 2.4], "fixed"),
        wall("over", [0.0, 2.6, 0.0], [0.1, 0.8, 1.2], "fixed"),
        json!({"id": "grenade", "position": [-4, 0.1, 1], "size": [0.1, 0.1, 0.1],
               "color": [1, 1, 1], "smoke": {"volume": 125, "life": 20}}),
    ];
    entities.extend(door.map(|motion| wall("door", [0.0, 1.1, 0.0], [0.1, 2.2, 1.2], motion)));
    let scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0],
        "camera": {"position": [0, 1, 9], "target": [0, 1, 0],
                   "projection": {"kind": "perspective", "fov_degrees": 60}},
        "physics": {"space": "3d"}, "entities": entities});
    parse_scene(&scene.to_string()).unwrap()
}

fn play(scene: &Scene, seconds: u64, rule: Rule, check: impl Fn(&World<()>)) {
    let game = OneRule(rule);
    let log = InputLog { format: 1, ticks: seconds * SECOND, players: None, spans: Vec::new() };
    let mut replay = Replay::new(&game, scene, &log);
    replay.run_until(log.ticks);
    check(replay.world());
}

const FIRST: Vec3 = Vec3::new(-2.0, 1.5, -2.0);
const SECOND_ROOM: Vec3 = Vec3::new(1.0, 1.0, 0.0);

#[test]
fn smoke_fills_a_room_and_leaves_through_the_door() {
    play(
        &rooms(None),
        6,
        |_| {},
        |world| {
            assert!(world.smoke_at(FIRST) > 0.9);
            assert!(world.smoke_at(Vec3::new(-5.9, 2.9, 2.9)) > 0.9, "up to the corners");
            assert!(world.smoke_at(Vec3::new(0.4, 1.0, 0.0)) > 0.2, "through the door");
            for outside in [[-6.3, 1.5, 0.0], [-3.0, 3.3, 0.0], [-3.0, 1.5, 3.3], [-3.0, -0.3, 0.0]]
            {
                assert!(world.smoke_at(outside.into()) < 0.01, "{outside:?}");
            }
            let seen =
                |from: [f32; 3], to: [f32; 3]| world.seen_through_smoke(from.into(), to.into());
            assert!(seen([-5.0, 1.0, 0.0], [-1.0, 1.0, 0.0]) < 0.01);
            assert!(seen([5.0, 1.0, 0.0], [4.0, 1.0, 2.0]) > 0.99);
        },
    );
}

#[test]
fn a_closed_door_stops_smoke_until_it_opens() {
    let scene = rooms(Some("kinematic"));
    play(
        &scene,
        4,
        |_| {},
        |world| {
            assert!(world.smoke_at(FIRST) > 0.9);
            assert!(world.smoke_at(Vec3::new(0.2, 1.0, 0.0)) < 0.01);
        },
    );
    let mut full = scene.clone();
    let grenade = full.entities.iter_mut().find(|it| it.smoke.is_some()).unwrap();
    grenade.smoke.as_mut().unwrap().volume = 170.0;
    let opens: Rule = |world| {
        if world.tick() == SECOND {
            world.bodies.remove("door");
        }
    };
    play(&full, 5, opens, |world| {
        assert!(world.smoke_at(SECOND_ROOM) > 0.9, "{}", world.smoke_at(SECOND_ROOM));
    });
}

#[test]
fn a_person_does_not_stop_smoke() {
    let mut scene = rooms(None);
    let person = json!({"id": "person", "shape": "capsule", "position": [-2, 1, -1],
        "size": [0.8, 1.8, 0.8], "color": [1, 1, 1], "physics": {"motion": "kinematic"}});
    scene.entities.push(serde_json::from_value(person).unwrap());
    play(&scene, 4, |_| {}, |world| assert!(world.smoke_at(Vec3::new(-2.0, 1.0, -1.0)) > 0.9));
}

const EYE: Vec3 = Vec3::new(-5.5, 1.5, -2.0);
const FAR: Vec3 = Vec3::new(-0.5, 1.5, -2.0);

#[test]
fn a_shot_opens_a_hole_that_closes() {
    let shoots: Rule = |world| {
        if world.tick() == 4 * SECOND - 1 {
            world.pierce_smoke(SmokeHole { from: EYE, to: FAR, radius: 0.3, seconds: 1.5 });
        }
    };
    let aside = Vec3::Z * 0.4;
    play(&rooms(None), 4, shoots, |world| {
        assert!(world.seen_through_smoke(EYE, FAR) > 0.95);
        assert!(world.seen_through_smoke(EYE + aside, FAR + aside) < 0.01, "only on its way");
        assert_eq!(world.smoke_holes().count(), 1);
    });
    play(&rooms(None), 5, shoots, |world| {
        let radius = world.smoke_holes().next().unwrap().radius;
        assert!((0.1..0.25).contains(&radius), "{radius}");
    });
    play(&rooms(None), 6, shoots, |world| {
        assert_eq!(world.smoke_holes().count(), 0);
        assert!(world.seen_through_smoke(EYE, FAR) < 0.01);
    });
}

#[test]
fn only_the_newest_holes_are_kept_and_a_wrong_one_does_nothing() {
    let shoots: Rule = |world| {
        let radius = if world.tick() % 2 == 0 { 0.1 } else { f32::NAN };
        world.pierce_smoke(SmokeHole { from: EYE, to: FAR, radius, seconds: 100.0 });
    };
    play(&rooms(None), 2, shoots, |world| {
        assert_eq!(world.smoke_holes().count(), forja_core::MAX_SMOKE_HOLES);
    });
}

#[test]
fn smoke_fades_ends_and_starts_again() {
    let mut scene = rooms(None);
    let grenade = scene.entities.iter_mut().find(|it| it.smoke.is_some()).unwrap();
    grenade.smoke.as_mut().unwrap().life = 4.0;
    let at = |seconds, rule: Rule| {
        let found = std::cell::Cell::new(0.0);
        play(&scene, seconds, rule, |world| {
            found.set(world.smoke_clouds().map(|it| it.strength).fold(0.0, f32::max));
        });
        found.get()
    };
    assert!((at(3, |_| {}) - 1.0).abs() < 0.02);
    assert_eq!(at(4, |_| {}), 0.0);
    let again: Rule = |world| {
        let tick = world.tick();
        if tick == 5 * SECOND {
            let smoke = world.bodies.get_mut("grenade").unwrap().smoke.as_mut().unwrap();
            *smoke = Smoke { start: tick, ..smoke.clone() };
        }
    };
    assert_eq!((at(5, again), at(7, again)), (0.0, 1.0));
    let removed: Rule = |world| {
        if world.tick() == SECOND {
            world.bodies.remove("grenade");
        }
    };
    assert_eq!(at(2, removed), 0.0);
}

#[test]
fn smoke_is_the_same_in_every_play_and_is_part_of_the_hash() {
    let shoots: Rule = |world| {
        if world.tick().is_multiple_of(50) {
            let ray = Ray { from: EYE, direction: FAR - EYE, length: 9.0 };
            let to = EYE + Vec3::X * world.cast_ray(&ray, "").map_or(9.0, |hit| hit.distance);
            world.pierce_smoke(SmokeHole { from: EYE, to, radius: 0.2, seconds: 1.0 });
        }
    };
    let scene = rooms(None);
    let log = InputLog { format: 1, ticks: 2 * SECOND, players: None, spans: Vec::new() };
    assert_eq!(first_divergence(&OneRule(shoots), &scene, &log).unwrap(), None);
    let hash = |rule| {
        let found = std::cell::Cell::new(0);
        play(&scene, 2, rule, |world| found.set(world.hash().unwrap()));
        found.get()
    };
    assert_ne!(hash(shoots), hash(|_| {}));
    // The same on every system, in development and in final builds.
    assert_eq!(hash(shoots), 0x3d85_761f_f49f_4bac, "{:#018x}", hash(shoots));
}
