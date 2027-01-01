//! The hairstyles of the example fall as they should.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use forja_core::{Game, Replay, Vec3, World};
use forja_schema::{InputLog, Scene, parse_scene};
use hair::Example;

const SCENE: &str = include_str!("../scene.json");

fn after_a_second(scene: &Scene, look: impl FnOnce(&World<()>)) {
    let ticks = u64::from(Example::TICKS_PER_SECOND);
    let inputs = InputLog { format: 1, ticks, players: None, spans: Vec::new() };
    let mut replay = Replay::new(&Example, scene, &inputs);
    replay.run_until(ticks);
    look(replay.world());
}

/// Its points seen from its entity, and how many each lock has.
fn points(world: &World<()>, id: &str) -> (Vec<Vec3>, usize) {
    let (body, thing) = (world.bodies.get(id).unwrap(), world.soft_thing(id).unwrap());
    let back = body.rotation.conjugate();
    (thing.points.iter().map(|it| back * (*it - body.position)).collect(), thing.row)
}

#[test]
fn the_parted_one_falls_to_both_sides_and_not_on_the_face() {
    after_a_second(&parse_scene(SCENE).unwrap(), |world| {
        let (points, row) = points(world, "parted");
        for lock in points.chunks(row) {
            let (root, tip) = (lock[0], lock[row - 1]);
            assert!(tip.y < -0.1, "it falls: {tip}");
            assert!(root.x * tip.x > 0.0, "it stays on its side: {root} {tip}");
            let is_on_the_face = |it: &Vec3| it.z > 0.07 && it.x.abs() < 0.04 && it.y < 0.0;
            assert!(!lock.iter().any(is_on_the_face), "{lock:?}");
        }
    });
}

#[test]
fn a_ponytail_goes_through_its_band_and_hangs_behind() {
    after_a_second(&parse_scene(SCENE).unwrap(), |world| {
        let (points, row) = points(world, "ponytail");
        let band = Vec3::new(0.0, 0.039, -0.111);
        for lock in points.chunks(row) {
            let nearest = lock.iter().map(|it| it.distance(band)).fold(f32::MAX, f32::min);
            // Half of what is between two of its points, and the room that each one has.
            assert!(nearest < 0.05, "{nearest}");
            let tip = lock[row - 1];
            assert!(tip.y < -0.1 && tip.z < -0.08 && tip.x.abs() < 0.08, "{tip}");
        }
    });
}
