//! Collisions with the tiles of a map.

use forja_schema::{Animation, Dig, Sheet, TileMap};

use super::*;

pub(crate) const SHAPES: [Shape; 3] = [Shape::Box, Shape::Ball, Shape::Capsule];

/// A scene with a map called `level`, with tiles of one metre, centred in the origin.
pub(crate) fn level(
    space: Space,
    rows: Vec<String>,
    level: EntityPhysics,
    things: Vec<Entity>,
) -> Scene {
    let wall = Animation { cells: vec![0], ticks: 1, once: false };
    let sheet = Sheet {
        image: "rock.png".to_string(),
        relief: None,
        smooth: false,
        thick: false,
        volume: 0.0,
        lit: false,
        cell: [8, 8],
        animations: [("wall".to_string(), wall)].into(),
    };
    let size = [rows[0].len() as f32, rows.len() as f32, 4.0];
    let legend = ["#", "="].map(|it| (it.to_string(), "wall".to_string())).into();
    // Without them nothing in a level looks ahead, unless it asks for it.
    let platforms = if rows.iter().any(|row| row.contains('=')) { "=" } else { "" };
    let map = TileMap {
        sheet: "rock".to_string(),
        legend,
        rows,
        platforms: platforms.to_string(),
        rim: None,
    };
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

pub(crate) fn rows(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| row.to_string()).collect()
}

pub(crate) fn thing(
    shape: Shape,
    width: f32,
    position: [f32; 3],
    physics: EntityPhysics,
) -> Entity {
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

#[test]
fn rules_open_and_close_single_tiles_under_what_rests() {
    fn dig(world: &mut World<()>) {
        match world.tick() {
            // Long enough for what rests to sleep.
            600 => world.set_tile("level", 1, 1, '.'),
            // In the middle of the way down.
            660 => world.set_tile("level", 1, 3, '#'),
            _ => {}
        }
    }
    for space in SPACES {
        for shape in SHAPES {
            let still = EntityPhysics { turns: false, ..dynamic() };
            let things = vec![thing(shape, 0.8, [-0.5, 1.0, 0.0], still)];
            let level = level(space, rows(&["....", "####", "....", "...."]), fixed(), things);
            let bottom_after = |ticks| {
                let thing = after(&level, ticks, dig, "thing");
                thing.position.y - thing.size.y / 2.0
            };
            assert!((bottom_after(600) - 1.0).abs() < 0.001, "{space:?} {shape:?}");
            assert!(bottom_after(640) < 0.9, "{space:?} {shape:?}");
            let end = bottom_after(900);
            assert!((end + 1.0).abs() < 0.001, "{space:?} {shape:?} {end}");
        }
    }
}

#[test]
fn a_change_of_tiles_does_not_make_what_rests_touch_again() {
    fn change_beside(world: &mut World<()>) {
        if world.tick() > SECOND {
            let tile = if world.tick().is_multiple_of(2) { '.' } else { '#' };
            world.set_tile("level", 3, 1, tile);
            let began = world.began_touching();
            assert!(began.is_empty(), "{} {began:?}", world.tick());
            assert_eq!(world.touching("thing"), ["level"], "{}", world.tick());
        }
    }
    for space in SPACES {
        for tiles in ["###.", "===."] {
            let things = vec![thing(Shape::Box, 0.8, [-1.5, 0.4, 0.0], dynamic())];
            let level = level(space, rows(&["....", tiles]), fixed(), things);
            let end = after(&level, 2 * SECOND, change_beside, "thing").position.y;
            assert!((end - 0.4).abs() < 0.001, "{space:?} {tiles} {end}");
        }
    }
}

#[test]
fn a_map_of_many_parts_is_one_thing() {
    fn roll(world: &mut World<()>) {
        let (one, two) = ("level".to_string(), "thing".to_string());
        let again = world.tick() > SECOND && world.began_touching().contains(&(one, two));
        assert!(!again, "it touched it all the time: {}", world.tick());
        if world.tick() == SECOND {
            world.bodies.get_mut("thing").unwrap().velocity.y = -10.0;
        }
    }
    // Each part has 4 rows of so many columns.
    let wall = vec!["#".repeat(1_000); 80];
    for space in SPACES {
        let smooth = EntityPhysics { friction: 0.0, turns: false, ..dynamic() };
        let things = vec![thing(Shape::Box, 0.8, [500.4, 38.0, 0.0], smooth)];
        let physics = Some(ScenePhysics { space, gravity: [-10.0, 0.0, 0.0] });
        let wall = Scene {
            physics,
            ..level(space, wall.clone(), EntityPhysics { friction: 0.0, ..fixed() }, things)
        };
        let end = after(&wall, 6 * SECOND, roll, "thing");
        assert!((end.velocity.y + 10.0).abs() < 0.1, "{space:?} {end:?}");
        assert!((end.position.x - 500.4).abs() < 0.02 && end.position.y < -11.0, "{end:?}");
    }
}

#[test]
fn the_rules_find_a_tile_by_its_place() {
    let mut turned = level(Space::Full, rows(&["#..", "..#"]), fixed(), Vec::new());
    turned.entities[0].position = [10.0, 0.0, 0.0];
    turned.entities[0].size = [6.0, 4.0, 1.0];
    at_the_start(&turned, |world| {
        assert_eq!(world.tile_at("level", Vec3::new(7.5, 1.5, 9.0)), Some((0, 0)));
        assert_eq!(world.tile_at("level", Vec3::new(12.5, -1.5, 0.0)), Some((2, 1)));
        assert_eq!(world.tile_at("level", Vec3::new(6.9, 1.5, 0.0)), None);
        assert_eq!(world.tile_at("level", Vec3::new(7.5, -2.1, 0.0)), None);
        assert_eq!(world.tile_centre("level", 2, 1), Some(Vec3::new(12.0, -1.0, 0.0)));
        assert_eq!(world.tile_centre("level", 3, 1), None);
        assert_eq!([0, 1, 3].map(|it| world.tile("level", it, 0)), [Some('#'), Some('.'), None]);
        assert_eq!(world.tile("moon", 0, 0), None);
    });
    turned.entities[0].rotation = [0.0, 0.0, 90.0];
    at_the_start(&turned, |world| {
        // The top left corner is now at the bottom left.
        let centre = world.tile_centre("level", 0, 0).unwrap();
        assert!(centre.distance(Vec3::new(9.0, -2.0, 0.0)) < 1e-5, "{centre}");
        assert_eq!(world.tile_at("level", centre), Some((0, 0)));
    });
}

#[test]
fn a_tile_that_cannot_change_says_why() {
    let cases: [(Rule, &str); 4] = [
        (|world| world.set_tile("moon", 0, 0, '#'), "`moon`, which does not exist"),
        (|world| world.set_tile("thing", 0, 0, '#'), "`thing`, which has no `map`"),
        (
            |world| world.set_tile("level", 1, 0, '#'),
            "`level`: the map `m` has no column 1 in row 0",
        ),
        (
            |world| world.set_tile("level", 0, 0, 'z'),
            "`level`: the `legend` of the map `m` has no `z`",
        ),
    ];
    for (rule, complaint) in cases {
        let level =
            level(Space::Flat, rows(&["#"]), fixed(), vec![cube("thing", [9.0; 3], fixed())]);
        let play = || after(&level, 1, rule, "level");
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(play)).unwrap_err();
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(message.contains(complaint), "{message}");
    }
}

#[test]
fn rules_dig_and_fill_in_metres_of_the_level_however_the_map_is_turned() {
    fn rule(world: &mut World<()>) {
        let level = &world.bodies["level"];
        let place = |x: f32, y: f32| level.position + level.rotation * Vec3::new(x, y, 0.0);
        let [hole, beside, sky] = [place(1.0, -1.0), place(-3.0, -1.0), place(1.0, 2.0)];
        let ball = |at: Vec3| Dig::Ball { middle: [at.x, at.y], radius: 0.9 };
        assert!([hole, beside].iter().all(|it| world.is_solid_at("level", *it)));
        let taken = world.dig("level", &ball(hole))[&'#'];
        assert!((taken - 2.54).abs() < 0.1, "{taken} of a circle");
        assert!(!world.is_solid_at("level", hole) && world.is_solid_at("level", beside));
        assert!(!world.is_solid_at("level", sky));
        let put = world.fill("level", &ball(sky), '#')[&'#'];
        assert!((put - 2.54).abs() < 0.1 && world.is_solid_at("level", sky), "{put}");
        assert!(!world.is_solid_at("moon", sky), "it does not exist");
    }
    let mut turned = level(Space::Flat, rows(&["....", "####", "####"]), fixed(), Vec::new());
    turned.entities[0].position = [10.0, 5.0, 0.0];
    turned.entities[0].size = [8.0, 6.0, 1.0];
    for angle in [0.0, 90.0, 180.0] {
        turned.entities[0].rotation = [0.0, 0.0, angle];
        after(&turned, 1, rule, "level");
    }
}

#[test]
fn what_is_dug_stops_things_where_its_edge_is() {
    fn dig(world: &mut World<()>) {
        // Long enough for what rests to sleep.
        if world.tick() == 600 {
            world.dig("level", &Dig::Ball { middle: [0.3, 1.0], radius: 1.5 });
        }
    }
    let ground = rows(&["......", "######", "######", "######"]);
    for space in SPACES {
        for x in [-0.6, 0.3] {
            let things = vec![thing(Shape::Ball, 0.8, [x, 1.5, 0.0], dynamic())];
            let level = level(space, ground.clone(), fixed(), things);
            let before = after(&level, 590, dig, "thing").position;
            assert!((before.y - 1.4).abs() < 0.01, "{space:?} {before}");
            let mut lowest = f32::INFINITY;
            play(&level, 600 + 8 * SECOND, dig, |world| {
                let at = world.bodies["thing"].position;
                let from_middle = at.distance(Vec3::new(0.3, 1.0, 0.0));
                let is_inside = at.y > 1.4 || from_middle < 1.12;
                assert!(world.tick() < 600 || is_inside, "{space:?} {x}: {at} in {}", world.tick());
                lowest = lowest.min(at.y);
            });
            assert!((lowest + 0.1).abs() < 0.02, "{space:?} {x}: the bottom, not {lowest}");
        }
    }
}

#[test]
fn nothing_trips_on_ground_that_is_dug_under_its_surface() {
    fn dig(world: &mut World<()>) {
        if world.tick() == 1 {
            world.dig("level", &Dig::Line { from: [-9.0, -1.0], to: [9.0, -0.8], radius: 0.6 });
            world.bodies.get_mut("thing").unwrap().velocity.x = 8.0;
        }
    }
    let ground =
        rows(&[".", ".", "#", "#", "#"].map(|it| it.repeat(20)).each_ref().map(String::as_str));
    for space in SPACES {
        for shape in SHAPES {
            let still = EntityPhysics { friction: 0.0, turns: false, ..dynamic() };
            let slippery = EntityPhysics { friction: 0.0, ..fixed() };
            let half = if shape == Shape::Capsule { 0.8 } else { 0.4 };
            let things = vec![thing(shape, 0.8, [-8.0, 0.5 + half, 0.0], still)];
            let level = level(space, ground.clone(), slippery, things);
            let end = after(&level, 2 * SECOND, dig, "thing");
            assert!((end.velocity.x - 8.0).abs() < 0.05, "{space:?} {shape:?} {end:?}");
            assert!((end.position.y - 0.5 - half).abs() < 0.01, "{space:?} {shape:?} {end:?}");
        }
    }
}

#[test]
fn the_front_of_a_dug_map_holds_things_too() {
    fn dig(world: &mut World<()>) {
        world.dig("level", &Dig::Ball { middle: [1.0, 0.0], radius: 0.9 });
    }
    let end = |x: f32| {
        let things = vec![thing(Shape::Box, 0.6, [x, 0.0, 2.5], dynamic())];
        let wall = level(Space::Full, rows(&["####", "####", "####"]), fixed(), things);
        let physics = Some(ScenePhysics { space: Space::Full, gravity: [0.0, 0.0, -10.0] });
        after(&Scene { physics, ..wall }, 2 * SECOND, dig, "thing").position.z
    };
    assert!((end(-0.35) - 2.3).abs() < 0.01, "beside the hole: {}", end(-0.35));
    assert!(end(1.0) < 0.0, "through the hole: {}", end(1.0));
}

/// Cuts a post in the first tick, and what fell in two parts later.
fn cut(world: &mut World<()>) {
    fn cut(world: &mut World<()>, id: &str, from: [f32; 2], to: [f32; 2]) -> Vec<String> {
        let hole = Dig::Line { from, to, radius: 0.1 };
        world.dig(id, &hole);
        world.drop_loose(id, &hole)
    }
    match world.tick() {
        1 => assert_eq!(cut(world, "level", [-2.0, -0.5], [2.0, -0.5]), ["level.1.0"]),
        400 => {
            let pieces = cut(world, "level.1.0", [0.0, -2.0], [0.0, 3.0]);
            assert_eq!(pieces, ["level.1.0.400.0", "level.1.0.400.1"]);
            assert!(!world.bodies.contains_key("level.1.0"), "nothing is left of it");
        }
        _ => {}
    }
}

#[test]
fn what_nothing_holds_falls_rests_and_breaks_again() {
    let post = rows(&["........", "...##...", "...##...", "...##...", "########"]);
    for space in SPACES {
        let level = level(space, post.clone(), fixed(), Vec::new());
        let piece = after(&level, 390, cut, "level.1.0");
        assert!(piece.tags.contains("loose") && piece.map.as_deref() == Some("m"), "{piece:?}");
        // The cut took 0.1 of it and as much of the part of the post that stays.
        let bottom = piece.position.y - piece.size.y / 2.0;
        assert_eq!(piece.size.truncate(), Vec3::new(2.0, 2.0, 0.0).truncate(), "{piece:?}");
        assert!((bottom + 0.7).abs() < 0.01, "{space:?} {bottom}");
        assert!(piece.position.x.abs() < 0.02 && piece.velocity.length() < 0.02, "{piece:?}");
        for (id, side) in [("level.1.0.400.0", -1.0), ("level.1.0.400.1", 1.0)] {
            let half = after(&level, 500, cut, id);
            assert!(half.position.x * side > 0.4, "{space:?} {half:?}");
            assert!((half.position.y - piece.position.y).abs() < 0.1, "{space:?} {half:?}");
        }
    }
}

#[test]
fn a_hole_that_cannot_be_dug_says_why() {
    const HOLE: Dig = Dig::Ball { middle: [0.0; 2], radius: 1.0 };
    let cases: [(Rule, &str); 5] = [
        (|world| drop(world.dig("moon", &HOLE)), "`moon`, which does not exist"),
        (|world| drop(world.dig("thing", &HOLE)), "`thing`, which has no `map`"),
        (|world| drop(world.fill("level", &HOLE, 'z')), "`z`, which the `legend` of `m`"),
        (|world| drop(world.drop_loose("moon", &HOLE)), "`moon`, which does not exist"),
        (|world| drop(world.drop_loose("thing", &HOLE)), "`thing`, which has no `map`"),
    ];
    for (rule, complaint) in cases {
        let level =
            level(Space::Flat, rows(&["#"]), fixed(), vec![cube("thing", [9.0; 3], fixed())]);
        let play = || after(&level, 1, rule, "level");
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(play)).unwrap_err();
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(message.contains(complaint), "{message}");
    }
}
