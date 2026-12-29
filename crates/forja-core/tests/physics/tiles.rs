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
        smooth: false,
        lit: false,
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

#[test]
fn what_fits_exactly_in_a_hole_rests_on_its_bottom() {
    for space in SPACES {
        // The size of a tile, the place of the map and how much wider than the hole the box is.
        for (tile, x, wider) in [
            (1.0, 0.0, 1e-4),
            (1.0, 0.0, 3e-3),
            (0.1, 0.0, 0.0),
            (0.3, 7.7, 0.0),
            (1.6, 100.1, 0.0),
        ] {
            let pit = rows(&["#.#", "#.#", "###", "###", "###"]);
            let (size, middle) = ([tile + wider, tile, tile], [x, tile * 0.6, 0.0]);
            let mut pit = level(space, pit, fixed(), vec![cube("thing", middle, dynamic())]);
            pit.entities[0].position[0] = x;
            pit.entities[0].size = [3.0 * tile, 5.0 * tile, 4.0 * tile];
            pit.entities[1].size = size;
            // The bottom is half a tile over the centre of the map.
            let end = after(&pit, 5 * SECOND, nothing, "thing").position.y;
            assert!((end - tile).abs() < 0.01 * tile, "{space:?} {tile} {wider}: {end}");
        }
    }
}

#[test]
fn things_rest_where_several_boxes_of_a_map_touch_them() {
    let beside_a_post = Entity {
        size: [1.6, 1.0, 1.0],
        ..cube("thing", [0.299, 1.0, 0.0], EntityPhysics { turns: false, ..dynamic() })
    };
    for space in SPACES {
        let post = rows(&[".#...", "##.##", "##.##"]);
        let post = level(space, post, fixed(), vec![beside_a_post.clone()]);
        let end = after(&post, 2 * SECOND, nothing, "thing").position.y;
        assert!((end - 1.0).abs() < 0.01, "{space:?} {end}");
    }
    // A map that lies down as the floor of a 3D level, with rows of different lengths.
    let floor = ["###.....", "########", "#######.", "########", "#####...", "########"];
    let still = EntityPhysics { turns: false, ..dynamic() };
    let crate_at = |index: usize| Entity {
        id: format!("crate_{index}"),
        size: [0.9; 3],
        ..cube("", [(index % 5) as f32 - 3.3, 2.7, (index / 5) as f32 * 1.1 - 2.4], still.clone())
    };
    let crates = (0..25).map(crate_at).collect();
    let mut lying = level(Space::Full, rows(&floor), fixed(), crates);
    lying.entities[0].rotation = [-90.0, 0.0, 0.0];
    let (mut resting, mut fallen) = (0, 0);
    play(&lying, 5 * SECOND, nothing, |world| {
        let heights = world.bodies.values().map(|body| body.position.y);
        resting = heights.clone().filter(|height| (2.44..2.46).contains(height)).count();
        fallen = heights.filter(|height| *height < -10.0).count();
    });
    // The others fell through the holes, and the last one is the floor.
    assert!(resting > 15 && resting + fallen == 25, "{resting} {fallen}");
}

/// Slides something along the right side of a wall with tiles of `tile` metres, pressed against it,
/// and says how far it was from the side at most and how much its speed changed.
fn slide(space: Space, rows: Vec<String>, tile: f32, thing: Entity, speed: f32) -> (f32, f32) {
    let size = [rows[0].len() as f32 * tile, rows.len() as f32 * tile, 4.0];
    let (side, top) = (size[0] / 2.0, size[1] / 2.0);
    let things = vec![Entity { position: [side + 0.4, top - 1.0, 0.3], ..thing }];
    let level = level(space, rows, EntityPhysics { friction: 0.0, ..fixed() }, things);
    let physics = Some(ScenePhysics { space, gravity: [-10.0, 0.0, 0.0] });
    let mut level = Scene { physics, ..level };
    level.entities[0].size = size;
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
            for (tile, speed) in [(1.0, 2.0), (1.0, 8.0), (1.0, 30.0), (1.0, 100.0), (0.05, 5.0)] {
                for fast in [false, true] {
                    let turns = shape == Shape::Ball;
                    let smooth = EntityPhysics { friction: 0.0, turns, fast, ..dynamic() };
                    let thing = thing(shape, 0.8, [0.0; 3], smooth);
                    let (furthest, change) = slide(space, wall.clone(), tile, thing, speed);
                    let what = format!("{space:?} {shape:?} {tile} {speed}: {furthest} {change}");
                    assert!(furthest < 0.02 && change < 0.01, "{what}");
                }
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
fn a_fast_shot_does_not_enter_a_tile() {
    for space in SPACES {
        for number in 0..180 {
            let rows = cave(number);
            let shape = SHAPES[number as usize % 3];
            let speed = [60.0, 150.0, 400.0][number as usize / 3 % 3];
            let (column, row) = (1..23)
                .flat_map(|row| (1..23).map(move |column| (column, row)))
                .filter(|(column, row)| rows[*row].as_bytes()[*column] == b'.')
                .nth(noise(number, 1) as usize % 200)
                .unwrap();
            let place = [column as f32 - 11.5, 11.5 - row as f32, 0.0];
            let shot = EntityPhysics { fast: true, bounce: 0.5, ..dynamic() };
            let level = level(space, rows.clone(), fixed(), vec![thing(shape, 0.3, place, shot)]);
            let side = Vec3::new(noise(number, 2) as f32, noise(number, 3) as f32, 0.0);
            let side = (side / u32::MAX as f32 - Vec3::new(0.5, 0.5, 0.0)).normalize();
            let (game, inputs) = (Push(side * speed), idle(40));
            let mut replay = Replay::new(&game, &level, &inputs);
            while replay.step() {
                let place = replay.world().bodies["thing"].position;
                if place.z.abs() > 1.8 {
                    break; // It bounced out of the cave, towards the camera or away from it.
                }
                let (column, row) = ((place.x + 12.0) as usize, (12.0 - place.y) as usize);
                assert_eq!(rows[row].as_bytes()[column], b'.', "{space:?} {number} {place}");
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
