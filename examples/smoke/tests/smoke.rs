//! The smoke of the example fills the room, leaves it only through its door, and ends.
#![allow(clippy::unwrap_used)]

use forja_core::{Game, Replay, Vec3, World};
use forja_schema::{InputLog, parse_scene};
use smoke::{CLOUD, Example, seen_through};

const SCENE: &str = include_str!("../scene.json");

fn after(seconds: u32, look: impl Fn(&World<()>)) {
    let scene = parse_scene(SCENE).unwrap();
    assert_eq!(Example.check_scene(&scene), []);
    let ticks = u64::from(seconds.saturating_mul(Example::TICKS_PER_SECOND));
    let inputs = InputLog { format: 1, ticks, players: None, spans: Vec::new() };
    let mut replay = Replay::new(&Example, &scene, &inputs);
    replay.run_until(ticks);
    look(replay.world());
}

/// How full the cell of a point is.
fn full(world: &World<()>, point: Vec3) -> f32 {
    let room = world.bodies.get(CLOUD.room).unwrap();
    let cell = ((point - room.position + room.size / 2.0) / 0.5).floor().to_array();
    room.grid.as_ref().unwrap().get(cell.map(|it| it as u32)).unwrap()[0]
}

#[test]
fn it_leaves_a_room_only_through_its_door_and_none_is_lost() {
    after(4, |world| {
        let grid = world.bodies.get(CLOUD.room).unwrap().grid.as_ref().unwrap();
        let cells: f32 = grid.cells().iter().map(|it| it[0] + it[2]).sum();
        assert!((cells * 0.125 - CLOUD.volume).abs() < 0.1, "{cells}");
        assert!(full(world, Vec3::new(0.2, 0.7, 0.2)) > 0.9, "in the room");
        assert!(full(world, Vec3::new(0.2, 0.7, 2.2)) > 0.9, "in front of its door");
        let sides = [1.8, 2.2].map(|z| full(world, Vec3::new(-2.8, 0.7, z)));
        assert!(sides[0] > 0.5 && sides[1] < 0.1, "both sides of a wall: {sides:?}");
    });
}

#[test]
fn it_hides_what_is_behind_until_it_ends() {
    let line = (Vec3::new(0.2, 1.2, 4.0), Vec3::new(0.2, 1.2, -3.0));
    let beside = (Vec3::new(6.0, 1.2, 4.0), Vec3::new(6.0, 1.2, -3.0));
    after(4, |world| {
        assert!(seen_through(world, CLOUD.room, line) < 0.01);
        assert!(seen_through(world, CLOUD.room, beside) > 0.99);
    });
    after(21, |world| assert!(seen_through(world, CLOUD.room, line) > 0.99));
}
