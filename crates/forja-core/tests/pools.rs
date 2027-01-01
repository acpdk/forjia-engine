//! What the rules see of the pools: what they pour, what floats in it, and that it repeats.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

use forja_core::{Game, Input, Replay, Simulation, Status, Vec3, World, first_divergence};
use forja_schema::{Diagnostic, Dig, InputLog, Scene, parse_scene};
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

/// A tank of 8 x 6 metres made of tiles of half a metre, open above, with the bottom at `y` = 0.5.
fn tank(things: &[Value], fill: &Value) -> Scene {
    let mut rows = vec!["#..............#"; 11];
    rows.push("################");
    let mut entities = vec![
        json!({"id": "ground", "position": [4, 3, 0], "size": [8, 6, 1], "color": [1, 1, 1],
               "map": "ground", "physics": {"motion": "fixed"}}),
        json!({"id": "pool", "position": [4, 3, 0], "size": [8, 6, 1], "color": [1, 1, 1],
               "pool": {"cell": 0.1, "fill": fill}}),
    ];
    entities.extend_from_slice(things);
    let scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0],
        "camera": {"position": [4, 3, 9], "target": [4, 3, 0],
                   "projection": {"kind": "orthographic", "height": 6}},
        "sheets": {"tiles": {"image": "tiles.png", "cell": [8, 8],
                             "animations": {"wall": {"cells": [0]}}}},
        "maps": {"ground": {"sheet": "tiles", "legend": {"#": "wall"}, "rows": rows}},
        "substances": {
            "lava": {"density": 2700, "viscosity": 500, "color": [1, 0.2, 0],
                     "turns_into": {"water": "stone"}},
            "stone": {"density": 2500, "friction": 1, "cohesion": 5000, "color": [0.1, 0.1, 0.1]},
            "water": {"density": 1000, "color": [0, 0.1, 0.2], "clarity": 2}},
        "physics": {"space": "2d"}, "entities": entities});
    parse_scene(&scene.to_string()).unwrap_or_else(|found| panic!("{found:?}"))
}

fn crate_of(id: &str, x: f32, density: f32) -> Value {
    json!({"id": id, "position": [x, 0.9, 0], "size": [0.8, 0.8, 1], "color": [1, 1, 1],
           "physics": {"motion": "dynamic", "density": density}})
}

fn water(height: f32) -> Value {
    json!([{"substance": "water", "position": [4, 0.5 + height / 2.0], "size": [7, height]}])
}

fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, players: None, spans: Vec::new() }
}

fn play(scene: &Scene, seconds: u64, rule: Rule, check: impl Fn(&World<()>)) {
    let (game, log) = (OneRule(rule), idle(seconds * SECOND));
    let mut replay = Replay::new(&game, scene, &log);
    replay.run_until(log.ticks);
    check(replay.world());
}

fn all_of(world: &World<()>, substance: &str) -> f32 {
    let found = world.substances_at("pool", Vec3::new(4.0, 3.0, 0.0), 10.0);
    found.get(substance).copied().unwrap_or_default()
}

#[test]
fn light_entities_float_and_heavy_ones_stay_at_the_bottom() {
    let scene = tank(&[crate_of("wood", 2.0, 300.0), crate_of("iron", 6.0, 7000.0)], &water(2.5));
    play(
        &scene,
        6,
        |_| {},
        |world| {
            let height = |id: &str| world.bodies[id].position.y;
            assert!(height("wood") > 2.2, "the wood is at {} m", height("wood"));
            assert!(height("iron") < 1.1, "the iron is at {} m", height("iron"));
        },
    );
}

#[test]
fn the_tiles_hold_all_the_water_until_one_of_them_goes() {
    let scene = tank(&[], &water(2.0));
    play(
        &scene,
        4,
        |_| {},
        |world| {
            let left = all_of(world, "water");
            assert!((13.0..14.5).contains(&left), "{left} square metres are left of 14");
        },
    );
    let open: Rule = |world| {
        if world.tick() == SECOND {
            world.set_tile("ground", 7, 11, '.');
        }
    };
    play(&scene, 8, open, |world| {
        let left = all_of(world, "water");
        assert!(left < 7.0, "{left} square metres did not fall through the hole");
    });
}

#[test]
fn the_rules_pour_and_take_and_know_how_much() {
    let rule: Rule = |world| {
        let at = Vec3::new(4.0, 4.0, 0.0);
        if world.tick() == 0 {
            let poured = world.pour("pool", "water", at, 0.5, Vec3::ZERO);
            assert!((0.7..0.9).contains(&poured), "it poured {poured} square metres");
            assert!(world.pour("pool", "water", at, 0.5, Vec3::ZERO) < 0.2, "it was full");
        }
        if world.tick() == SECOND {
            let before = all_of(world, "water");
            let taken = world.scoop("pool", Vec3::new(4.0, 0.5, 0.0), 1.0)["water"];
            assert!(taken > 0.05);
            assert!((before - taken - all_of(world, "water")).abs() < 0.001);
        }
    };
    play(&tank(&[], &json!([])), 2, rule, |_| {});
}

#[test]
fn lava_turns_into_stone_where_it_touches_water() {
    let rule: Rule = |world| {
        if world.tick() < SECOND {
            world.pour("pool", "lava", Vec3::new(4.0, 4.5, 0.0), 0.3, Vec3::ZERO);
        }
    };
    play(&tank(&[], &water(1.0)), 3, rule, |world| {
        assert!(all_of(world, "stone") > 0.1);
        assert!(all_of(world, "water") > 6.0, "the water did not stay");
    });
}

#[test]
fn a_pool_repeats_and_is_saved_to_the_last_bit() {
    let rule: Rule = |world| {
        if world.tick() % 3 == 0 {
            let dice = world.random_u32() % 8;
            let at = Vec3::new(2.0 + dice as f32 / 2.0, 4.0, 0.0);
            world.pour("pool", "lava", at, 0.2, Vec3::new(1.0, 0.0, 0.0));
        }
    };
    let scene = tank(&[crate_of("wood", 2.0, 300.0)], &water(1.5));
    let (game, log) = (OneRule(rule), idle(2 * SECOND));
    assert_eq!(first_divergence(&game, &scene, &log).unwrap(), None);
    let mut replay = Replay::new(&game, &scene, &log);
    replay.run_until(151);
    let save = replay.world().save().unwrap();
    let read = Simulation::resume(&game, &scene, &save).unwrap();
    assert_eq!(read.world().hash().unwrap(), replay.world().hash().unwrap());
    assert_eq!(read.world().save().unwrap(), save);
}

#[test]
fn water_goes_into_what_is_dug_and_out_of_a_hole_thinner_than_a_tile() {
    const PIT: Dig = Dig::Ball { middle: [2.25, 0.55], radius: 0.3 };
    const HOLE: Dig = Dig::Line { from: [6.25, 0.7], to: [6.25, -0.2], radius: 0.2 };
    let in_pit = |world: &World<()>| {
        world.substances_at("pool", Vec3::new(2.25, 0.38, 0.0), 0.12).get("water").copied()
    };
    let scene = tank(&[], &water(2.0));
    play(&scene, 1, |_| {}, |world| assert_eq!(in_pit(world), None));
    let pit: Rule = |world| {
        if world.tick() == SECOND {
            world.dig("ground", &PIT);
        }
    };
    play(&scene, 4, pit, |world| {
        assert!(in_pit(world) > Some(0.03), "the pit has {:?}", in_pit(world));
        assert!(all_of(world, "water") > 12.5, "{} are left", all_of(world, "water"));
    });
    let hole: Rule = |world| {
        if world.tick() == SECOND {
            world.dig("ground", &HOLE);
        }
    };
    play(&scene, 8, hole, |world| {
        let left = all_of(world, "water");
        assert!(left < 9.0, "{left} square metres did not fall through the hole");
    });
}

#[test]
fn pieces_of_the_ground_that_fall_float_or_sink_by_their_density() {
    fn drop_with(world: &mut World<()>, density: f32) {
        const LUMP: Dig = Dig::Line { from: [3.0, 4.0], to: [4.5, 4.3], radius: 0.4 };
        if world.tick() == 0 {
            world.fill("ground", &LUMP, '#');
            for piece in world.drop_loose("ground", &LUMP) {
                let piece = world.bodies.get_mut(&piece).unwrap();
                piece.physics.as_mut().unwrap().density = density;
                piece.tags.insert("lump".to_string());
            }
        }
    }
    let height = |world: &World<()>| {
        let mut lumps = world.bodies.values().filter(|it| it.tags.contains("lump"));
        let lump = lumps.next().unwrap();
        assert!(lumps.next().is_none());
        lump.position.y
    };
    let scene = tank(&[], &water(2.5));
    play(
        &scene,
        6,
        |world| drop_with(world, 300.0),
        |world| {
            assert!(height(world) > 2.3, "the light one is at {} m", height(world));
            assert!(all_of(world, "water") > 16.0, "{} are left", all_of(world, "water"));
        },
    );
    play(
        &scene,
        6,
        |world| drop_with(world, 3000.0),
        |world| {
            assert!(height(world) < 1.2, "the heavy one is at {} m", height(world));
        },
    );
}
