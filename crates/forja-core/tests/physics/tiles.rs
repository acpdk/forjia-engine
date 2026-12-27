//! Collisions with the tiles of a map.

use forja_schema::{Animation, Sheet, TileMap};

use super::*;

const SHAPES: [Shape; 3] = [Shape::Box, Shape::Ball, Shape::Capsule];

/// A scene with a map called `level`, with tiles of one metre, centred in the origin.
fn level(space: Space, rows: Vec<String>, level: EntityPhysics, things: Vec<Entity>) -> Scene {
    let wall = Animation { cells: vec![0], ticks: 1, once: false };
    let sheet = Sheet {
        image: "rock.png".to_string(),
        relief: None,
        cell: [8, 8],
        animations: [("wall".to_string(), wall)].into(),
    };
    let size = [rows[0].len() as f32, rows.len() as f32, 4.0];
    let legend = [("#".to_string(), "wall".to_string())].into();
    let map = TileMap { sheet: "rock".to_string(), legend, rows };
    let level = Entity { size, map: Some("m".to_string()), ..cube("level", [0.0; 3], level) };
    let scene = Scene {
        sheets: [("rock".to_string(), sheet)].into(),
        maps: [("m".to_string(), map)].into(),
        entities: [level].into_iter().chain(things).collect(),
        ..scene(space, Vec::new())
    };
    assert_eq!(scene.validate(), []);
    scene
}

fn rows(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| row.to_string()).collect()
}

fn thing(shape: Shape, width: f32, position: [f32; 3], physics: EntityPhysics) -> Entity {
    let height = if shape == Shape::Capsule { 2.0 * width } else { width };
    Entity { shape, size: [width, height, width], ..cube("thing", position, physics) }
}

#[test]
fn things_rest_on_tiles_and_fall_through_the_empty_ones() {
    for space in SPACES {
        for shape in SHAPES {
            let play = |x| {
                let physics = EntityPhysics { turns: false, ..dynamic() };
                let things = vec![thing(shape, 0.8, [x, 2.5, 0.0], physics)];
                after(
                    &level(space, rows(&["....", "#.##"]), fixed(), things),
                    240,
                    nothing,
                    "thing",
                )
            };
            // Over one tile, over the hole and over where two tiles meet.
            for x in [-1.5, 1.0] {
                let resting = play(x);
                let gap = resting.position.y - resting.size.y / 2.0;
                assert!(gap.abs() < 0.001, "{space:?} {resting:?}");
                assert!((resting.position.x - x).abs() < 0.001, "{space:?} {resting:?}");
            }
            assert!(play(-0.5).position.y < -10.0, "{space:?} {shape:?}");
        }
    }
}

/// Slides something along the right side of a wall, pressed against it, and says how far it was
/// from the side at most and how much its speed changed.
fn slide(space: Space, rows: Vec<String>, shape: Shape, speed: f32) -> (f32, f32) {
    let (side, top) = (rows[0].len() as f32 / 2.0, rows.len() as f32 / 2.0);
    let smooth = EntityPhysics { friction: 0.0, turns: shape == Shape::Ball, ..dynamic() };
    let things = vec![thing(shape, 0.8, [side + 0.4, top - 10.0, 0.3], smooth)];
    let level = level(space, rows, EntityPhysics { friction: 0.0, ..fixed() }, things);
    let physics = Some(ScenePhysics { space, gravity: [-10.0, 0.0, 0.0] });
    let level = Scene { physics, ..level };
    let game = Push(Vec3::new(0.0, -speed, 0.0));
    let inputs = idle(2 * SECOND);
    let mut replay = Replay::new(&game, &level, &inputs);
    let (mut furthest, mut change) = (0.0_f32, 0.0);
    while replay.step() {
        let thing = &replay.world().bodies["thing"];
        furthest = furthest.max((thing.position.x - side - 0.4).abs());
        change = (thing.velocity.y + speed).abs() / speed;
    }
    (furthest, change)
}

/// Gives `thing` a velocity in the first tick.
struct Push(Vec3);

impl Game for Push {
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
            world.bodies.get_mut("thing").unwrap().velocity = self.0;
        }
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

#[test]
fn nothing_trips_where_two_tiles_meet() {
    // Behind the smooth side, the length of each row is different.
    let wall: Vec<String> =
        (0..230).map(|row| [".###", "..##", "####", "...#", "#.##"][row % 5].to_string()).collect();
    for space in SPACES {
        for shape in SHAPES {
            for speed in [2.0, 8.0, 30.0, 100.0] {
                let (furthest, change) = slide(space, wall.clone(), shape, speed);
                let what = format!("{space:?} {shape:?} at {speed}: {furthest} {change}");
                assert!(furthest < 0.02 && change < 0.01, "{what}");
            }
        }
    }
}

/// Walls of a cave, always the same for the same `seed`, closed all around.
fn cave(seed: u32) -> Vec<String> {
    let is_wall = |column: u32, row: u32| {
        let edge = [column, row].iter().any(|it| [0, 23].contains(it));
        edge || noise(seed * 1000 + row, column) % 100 < 35
    };
    let tile = |column, row| if is_wall(column, row) { '#' } else { '.' };
    (0..24).map(|row| (0..24).map(|column| tile(column, row)).collect()).collect()
}

fn noise(one: u32, two: u32) -> u32 {
    let mixed = one.wrapping_mul(0x9E37_79B1) ^ two.wrapping_mul(0x85EB_CA77);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0xC2B2_AE3D);
    mixed ^ (mixed >> 13)
}

/// Every second pushes everything to one of eight sides, and keeps it in front of the tiles.
fn shake(world: &mut World<()>) {
    const SIDES: [(f32, f32); 8] = [
        (30.0, 0.0),
        (-30.0, 30.0),
        (0.0, -30.0),
        (30.0, 30.0),
        (-30.0, 0.0),
        (30.0, -30.0),
        (0.0, 30.0),
        (-30.0, -30.0),
    ];
    let (second, rest) = (world.tick() / SECOND, world.tick() % SECOND);
    for body in world.bodies.values_mut().filter(|body| body.map.is_none()) {
        if rest == 0 {
            let (x, y) = SIDES[second as usize % SIDES.len()];
            body.velocity += Vec3::new(x, y, 0.0);
        }
        body.velocity.z = 0.0;
    }
}

#[test]
fn nothing_ends_inside_a_tile() {
    for space in SPACES {
        for seed in 0..4 {
            let rows = cave(seed);
            let mut things = Vec::new();
            for (row, text) in rows.iter().enumerate() {
                for (column, tile) in text.chars().enumerate() {
                    let number = things.len();
                    if tile == '.' && number < 90 && (row + column) % 3 == 0 {
                        let place = [column as f32 - 11.5, 11.5 - row as f32, 0.0];
                        let physics = EntityPhysics { fast: number % 2 == 0, ..dynamic() };
                        let id = format!("thing_{number}");
                        things
                            .push(Entity { id, ..thing(SHAPES[number % 3], 0.4, place, physics) });
                    }
                }
            }
            assert!(things.len() > 60);
            let level = level(space, rows.clone(), fixed(), things);
            play(&level, 6 * SECOND, shake, |world| {
                for (id, body) in world.bodies.iter().filter(|(_, body)| body.map.is_none()) {
                    let place = body.position;
                    let (column, row) = ((place.x + 12.0) as usize, (12.0 - place.y) as usize);
                    let tile = rows.get(row).and_then(|row| row.chars().nth(column));
                    assert_eq!(tile, Some('.'), "{space:?} {seed} {id} {}", world.tick());
                }
            });
        }
    }
}

#[test]
fn a_fast_shot_does_not_cross_a_tile() {
    for space in SPACES {
        for shape in SHAPES {
            for (speed, start) in [(60.0, 0.0), (150.0, 0.3), (400.0, 0.7)] {
                let shot = EntityPhysics { fast: true, ..dynamic() };
                let things = vec![thing(shape, 0.1, [-9.0 - start, 0.07, 0.0], shot)];
                let level = level(space, vec!["#".to_string(); 40], fixed(), things);
                let (game, inputs) = (Push(Vec3::new(speed, 0.0, 0.0)), idle(SECOND));
                let mut replay = Replay::new(&game, &level, &inputs);
                while replay.step() {
                    let shot = &replay.world().bodies["thing"];
                    assert!(shot.position.x < 0.0, "{space:?} {speed} {shot:?}");
                }
            }
        }
    }
}

#[test]
fn rays_and_sensors_find_the_tiles_and_not_the_holes() {
    for space in SPACES {
        let spikes = EntityPhysics { sensor: true, ..EntityPhysics::new(Motion::Kinematic) };
        let floats = |id: &str, x: f32| Entity {
            size: [0.5; 3],
            ..cube(id, [x, 0.0, 0.0], EntityPhysics::new(Motion::Kinematic))
        };
        let things = vec![floats("in", -1.0), floats("out", 0.0)];
        let level = |physics| level(space, rows(&["#.#"]), physics, things.clone());
        at_the_start(&level(spikes), |world| {
            assert_eq!(world.touching("level"), ["in"], "{space:?}");
        });
        at_the_start(&level(fixed()), |world| {
            let down = |x: f32| {
                let ray =
                    Ray { from: Vec3::new(x, 5.0, 0.0), direction: Vec3::NEG_Y, length: 10.0 };
                world.cast_ray(&ray, "in").map(|hit| (hit.entity, hit.distance.round()))
            };
            assert_eq!(down(-1.0), Some(("level".to_string(), 5.0)));
            assert_eq!(down(0.0).unwrap().0, "out");
            assert_eq!(down(0.4), None);
        });
    }
}

#[test]
fn a_map_moves_turns_and_changes_during_the_game() {
    fn lift(world: &mut World<()>) {
        world.bodies.get_mut("level").unwrap().velocity.y = 1.0;
    }
    fn swap(world: &mut World<()>) {
        if world.tick() == SECOND {
            world.bodies.get_mut("level").unwrap().map = Some("holes".to_string());
        }
    }
    let on_top = || vec![thing(Shape::Box, 0.8, [0.0, 0.9, 0.0], dynamic())];
    for space in SPACES {
        let kinematic = || EntityPhysics::new(Motion::Kinematic);
        let carried = level(space, rows(&["###"]), kinematic(), on_top());
        let height = after(&carried, 2 * SECOND, lift, "thing").position.y;
        assert!((height - 2.9).abs() < 0.03, "{space:?} {height}");

        // The column of tiles lies down and becomes the floor.
        let mut turned = level(space, rows(&["#", "#", "#"]), fixed(), on_top());
        turned.entities[0].rotation = [0.0, 0.0, 90.0];
        turned.entities[1].position[0] = 1.0;
        let thing = after(&turned, 2 * SECOND, nothing, "thing");
        assert!((thing.position.y - 0.9).abs() < 0.01, "{space:?} {thing:?}");

        let mut opens = level(space, rows(&["###"]), fixed(), on_top());
        let holes = TileMap { rows: rows(&["..."]), ..opens.maps["m"].clone() };
        opens.maps.insert("holes".to_string(), holes);
        assert!(after(&opens, SECOND, swap, "thing").position.y > 0.8, "{space:?}");
        assert!(after(&opens, 3 * SECOND, swap, "thing").position.y < -5.0, "{space:?}");
    }
}

#[test]
fn a_map_that_cannot_collide_says_who_has_it() {
    fn unknown(world: &mut World<()>) {
        world.bodies.get_mut("level").unwrap().map = Some("moon".to_string());
    }
    fn falling(world: &mut World<()>) {
        world.bodies.get_mut("level").unwrap().physics = Some(dynamic());
    }
    let cases: [(Rule, &str); 2] = [
        (unknown, "level.map: the scene has no map `moon`"),
        (falling, "level.physics.motion: nothing can push a tile map"),
    ];
    for space in SPACES {
        for (rule, complaint) in cases {
            let level = level(space, rows(&["#"]), fixed(), Vec::new());
            let play = || after(&level, 1, rule, "level");
            let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(play)).unwrap_err();
            let message = panic.downcast_ref::<String>().unwrap();
            assert!(message.contains(complaint), "{message}");
        }
    }
}
