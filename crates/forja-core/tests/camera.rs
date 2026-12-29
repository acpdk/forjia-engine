//! The camera follows an entity and shakes, and backdrops go by.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_core::{
    Body, Game, Input, Levels, MAX_SHAKE, Replay, Seen, Simulation, Status, Vec3, View, World,
};
use forja_schema::{Backdrop, Diagnostic, InputLog, Scene, parse_scene};
use serde_json::{Value, json};

/// Moves `hero` as the function says for each tick, and shakes the picture at a tick.
struct Walker {
    speed: fn(u64) -> Vec3,
    shakes_at: Option<u64>,
}

const STILL: Walker = Walker { speed: |_| Vec3::ZERO, shakes_at: None };

impl Game for Walker {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        let step = (self.speed)(world.tick()) * Self::TICK_SECONDS;
        world.bodies.get_mut("hero").unwrap().position += step;
        if self.shakes_at == Some(world.tick()) {
            world.shake(0.05, 0.5);
        }
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

/// 16 pixels for each metre, and 9 metres from top to bottom.
fn scene(follow: Value, is_pixel_art: bool) -> Scene {
    let mut scene = json!({"format": 1, "seed": 1, "background": [0, 0, 0], "follow": follow,
        "camera": {"position": [0, 0, 20], "target": [0, 0, 0],
                   "projection": {"kind": "orthographic", "height": 9}},
        "entities": [{"id": "hero", "position": [3, 1, 0], "size": [1, 1, 1], "color": [1, 1, 1]}]});
    if is_pixel_art {
        scene["pixels"] = json!({"width": 256, "height": 144});
    }
    parse_scene(&scene.to_string()).unwrap()
}

fn log(ticks: u64) -> InputLog {
    InputLog { format: 1, ticks, spans: Vec::new() }
}

const VIEW: View = View { aspect: 16.0 / 9.0, tick_seconds: Walker::TICK_SECONDS, shake: 1.0 };

fn seen_from(aspect: f32, world: &World<()>) -> [f32; 3] {
    world.seen(&View { aspect, ..VIEW }).camera.target
}

#[test]
fn the_camera_starts_at_the_entity_and_stays_behind_it_as_long_as_asked() {
    let scene = scene(json!({"entity": "hero", "offset": [0, 2, 0], "smooth": 0.25}), false);
    let game = Walker { speed: |_| Vec3::X * 4.0, shakes_at: None };
    let inputs = log(600);
    let mut replay = Replay::new(&game, &scene, &inputs);
    assert_eq!(replay.world().camera.target, [3.0, 3.0, 0.0]);
    assert_eq!(replay.world().camera.position, [3.0, 3.0, 20.0], "it keeps its distance");
    let mut before = 0.0;
    while replay.step() {
        let world = replay.world();
        let behind = world.bodies["hero"].position.x - world.camera.target[0];
        assert!(behind >= before - 1e-3, "it never comes nearer in jumps: {before} to {behind}");
        before = behind;
    }
    assert!((before - 1.0).abs() < 0.03, "a quarter of a second at 4 m/s, not {before}");
}

#[test]
fn a_camera_that_is_not_smooth_is_never_behind_and_a_free_box_does_not_move_it() {
    let follow = json!({"entity": "hero", "smooth": 0, "free": [2, 1]});
    let scene = scene(follow, false);
    let game =
        Walker { speed: |tick| if tick < 240 { Vec3::X } else { Vec3::NEG_X }, shakes_at: None };
    let inputs = log(480);
    let mut replay = Replay::new(&game, &scene, &inputs);
    let camera = |replay: &Replay<Walker>| replay.world().camera.target[0];
    replay.run_until(119);
    assert_eq!(camera(&replay), 3.0, "the hero walked almost a metre");
    replay.run_until(240);
    assert!((camera(&replay) - 4.0).abs() < 1e-3, "and one more: {}", camera(&replay));
    replay.run_until(470);
    assert!((camera(&replay) - 4.0).abs() < 1e-3, "two metres back are free");
    replay.run_until(480);
}

#[test]
fn the_picture_stays_inside_the_limits_whatever_its_shape() {
    let limits = json!({"low": [-10, 0], "high": [30, 20]});
    let scene = scene(json!({"entity": "hero", "smooth": 0, "limits": limits}), false);
    let mut simulation = Simulation::new(&STILL, &scene);
    simulation.step(&Input::from(&log(1).at(0)));
    let world = simulation.world();
    // The hero is at 3, 1, and half of the picture measures 4.5 metres up and down.
    assert_eq!(seen_from(1.0, world), [3.0, 4.5, 0.0]);
    assert_eq!(seen_from(4.0, world), [8.0, 4.5, 0.0], "a wide picture touches the left side");
    assert_eq!(
        seen_from(9.0, world),
        [10.0, 4.5, 0.0],
        "one wider than the level shows its middle"
    );
    assert_eq!(world.camera.target, [3.0, 1.0, 0.0], "the rules see no picture");
}

#[test]
fn a_new_level_starts_with_its_own_camera_at_its_entity() {
    struct Leaver;
    impl Game for Leaver {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];
        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, _: &Input<Self>) {
            world.shake(0.1, 1.0);
            world.enter("cave");
        }
        fn enter(&self, world: &mut World<()>, _: &Scene, _: &BTreeMap<String, Body>) {
            world.bodies.get_mut("hero").unwrap().position.x = 70.0;
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }
    let mut first = scene(json!({"entity": "hero"}), true);
    first.levels = ["cave".to_string()].into();
    let cave = scene(json!({"entity": "hero", "offset": [0, 3, 0]}), true);
    let others = [("cave".to_string(), cave)].into();
    let mut simulation = Simulation::new(&Leaver, Levels { first: &first, others: &others });
    simulation.step(&Input::from(&log(1).at(0)));
    let world = simulation.world();
    assert_eq!((world.camera.target, world.shake_now()), ([70.0, 4.0, 0.0], 0.0));
    assert_eq!(seen_from(1.0, world), [70.0, 4.0, 0.0]);
}

/// The pixels of the camera and of the left side of the hero in the picture.
fn pixels_of(world: &World<()>) -> [f32; 2] {
    let camera = world.seen(&VIEW).camera.target[0] * 16.0;
    assert!((camera - camera.round()).abs() < 1e-2, "the camera is on a whole pixel: {camera}");
    let hero = ((world.bodies["hero"].position.x - 0.5) * 16.0 + 0.501).floor();
    [camera.round(), hero - camera.round()]
}

#[test]
fn in_pixel_art_neither_the_hero_nor_the_level_shakes() {
    let speeds: [fn(u64) -> Vec3; 6] = [
        |_| Vec3::X * 0.9,
        |_| Vec3::X * 3.3,
        |_| Vec3::X * 7.5,
        |_| Vec3::X * 7.77,
        |_| Vec3::X * 13.1,
        |_| Vec3::X * 40.0,
    ];
    for smooth in [0.0, 0.1, 0.3] {
        let scene = scene(json!({"entity": "hero", "smooth": smooth}), true);
        for (index, speed) in speeds.into_iter().enumerate() {
            let game = Walker { speed, shakes_at: None };
            let inputs = log(1200);
            let mut replay = Replay::new(&game, &scene, &inputs);
            let mut pictures = vec![pixels_of(replay.world())];
            while replay.step() {
                pictures.push(pixels_of(replay.world()));
            }
            let name = format!("smooth {smooth}, speed {index}");
            assert!(pictures.is_sorted_by(|a, b| a[0] <= b[0]), "the level goes back: {name}");
            let steady = &pictures[600..];
            let places = steady.iter().map(|it| it[1]);
            let (low, high) =
                (places.clone().fold(f32::MAX, f32::min), places.fold(f32::MIN, f32::max));
            assert_eq!(low, high, "the hero shakes in the picture: {name}");
        }
    }
}

#[test]
fn a_shake_moves_only_the_picture_and_ends() {
    let scene = scene(json!({"entity": "hero"}), false);
    let shaken = Walker { speed: |_| Vec3::X, shakes_at: Some(5) };
    let calm = Walker { speed: |_| Vec3::X, shakes_at: None };
    let inputs = log(100);
    let (mut one, mut other) =
        (Replay::new(&shaken, &scene, &inputs), Replay::new(&calm, &scene, &inputs));
    let mut far = Vec::new();
    while one.step() && other.step() {
        let (one, other) = (one.world(), other.world());
        assert_eq!((&one.bodies, &one.camera), (&other.bodies, &other.camera));
        let without = other.seen(&VIEW).camera;
        assert_eq!(one.seen(&View { shake: 0.0, ..VIEW }).camera, without, "a player without it");
        let (from, to) = (Vec3::from(without.target), Vec3::from(one.seen(&VIEW).camera.target));
        far.push((to - from).abs().max_element() / 9.0);
        assert!(far.last().unwrap() <= &(one.shake_now() + 1e-6));
    }
    assert_eq!(far[..5], [0.0; 5]);
    assert!(far[5..30].iter().any(|it| *it > 0.015), "{far:?}");
    assert_eq!(far[65..], [0.0; 35], "half a second is 60 ticks");
}

#[test]
fn the_strongest_shake_is_seen_and_none_is_too_strong() {
    let scene = scene(json!({"entity": "hero"}), false);
    struct Quake;
    impl Game for Quake {
        type State = Vec<f32>;
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];
        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) -> Vec<f32> {
            Vec::new()
        }
        fn step(&self, world: &mut World<Vec<f32>>, _: &Input<Self>) {
            world.shake(0.01, 1.0);
            if world.tick() == 3 {
                world.shake(9.0, 0.1);
            }
            let now = world.shake_now();
            world.state.push(now);
        }
        fn status(&self, _: &World<Vec<f32>>) -> Status {
            Status::Playing
        }
    }
    let inputs = log(30);
    let mut replay = Replay::new(&Quake, &scene, &inputs);
    replay.run_until(30);
    let strengths = &replay.world().state;
    assert_eq!(strengths[..4], [0.01, 0.01, 0.01, MAX_SHAKE]);
    assert!(strengths[4] > 0.15 && strengths[4] < MAX_SHAKE);
    assert_eq!(strengths[20..], [0.01; 10], "the earthquake goes on after the blow");
}

#[test]
fn a_saved_game_goes_on_with_its_camera_and_its_shake() {
    for is_pixel_art in [false, true] {
        let scene = scene(json!({"entity": "hero", "smooth": 0.3}), is_pixel_art);
        let game = Walker { speed: |_| Vec3::X * 5.3, shakes_at: Some(20) };
        let (start, rest) = (log(40), log(60));
        let mut replay = Replay::new(&game, &scene, &start);
        replay.run_until(40);
        let save = replay.world().save().unwrap();
        let resumed = Simulation::resume(&game, &scene, &save).unwrap();
        let mut resumed = Replay::of(resumed, &rest);
        let whole = log(100);
        let mut whole = Replay::new(&game, &scene, &whole);
        whole.run_until(40);
        while resumed.step() && whole.step() {
            assert_eq!(resumed.world().hash().unwrap(), whole.world().hash().unwrap());
            let [one, other] = [&resumed, &whole].map(|it| it.world().seen(&VIEW).camera);
            assert_eq!(one, other);
        }
    }
}

#[test]
fn a_game_without_camera_help_has_nothing_new_in_its_save() {
    let mut scene = scene(json!({"entity": "hero"}), true);
    scene.follow = None;
    let save = Simulation::new(&STILL, &scene).world().save().unwrap();
    for name in ["follow", "shaking", "small_picture", "backdrop"] {
        assert!(!save.contains(name), "{name}: {save}");
    }
}

fn seen_at(x: f32, is_pixel_art: bool) -> Seen {
    let mut scene = scene(json!({"entity": "hero"}), is_pixel_art);
    scene.entities[0].position = [x, 0.0, 0.0];
    Simulation::new(&STILL, &scene).world().seen(&VIEW)
}

fn backdrop(speed: f32, repeats: bool) -> Backdrop {
    Backdrop { speed: [speed, 1.0], repeat: [repeats, false], drift: [0.0; 2] }
}

#[test]
fn a_backdrop_goes_by_at_its_speed_and_is_at_its_place_when_seen_there() {
    let place = Vec3::new(10.0, 2.0, -5.0);
    let in_picture = |speed, x: f32| {
        let copies = seen_at(x, false).copies(&backdrop(speed, false), place, Vec3::ONE);
        assert_eq!(copies.len(), 1);
        assert_eq!((copies[0].1.y, copies[0].1.z), (2.0, -5.0));
        copies[0].1.x - x
    };
    for speed in [0.0, 0.5, 1.0, 2.0] {
        assert_eq!(in_picture(speed, 10.0), 0.0);
        assert_eq!(in_picture(speed, 14.0), -4.0 * speed);
    }
}

#[test]
fn a_backdrop_that_repeats_covers_the_picture_without_holes_or_waste() {
    for is_pixel_art in [false, true] {
        for step in 0_u8..200 {
            let x = f32::from(step) * 0.37 - 30.0;
            let seen = seen_at(x, is_pixel_art);
            let copies = seen.copies(&backdrop(0.3, true), Vec3::ZERO, Vec3::new(3.0, 9.0, 1.0));
            let places: Vec<f32> = copies.iter().map(|(_, place)| place.x).collect();
            let middle = seen.camera.target[0];
            assert!(places[0] - 1.5 <= middle - 8.0 + 1e-4, "{x}: {places:?}");
            assert!(places.last().unwrap() + 1.5 >= middle + 8.0 - 1e-4, "{x}: {places:?}");
            assert!((6..=7).contains(&places.len()), "{x}: {places:?}");
            for pair in places.windows(2) {
                assert!((pair[1] - pair[0] - 3.0).abs() < 1e-4, "{x}: {places:?}");
            }
            let pixel = (places[0] - 1.5) * 16.0;
            assert!(!is_pixel_art || (pixel - pixel.round()).abs() < 1e-2, "{x}: {pixel}");
        }
    }
}

#[test]
fn a_backdrop_drifts_and_its_copies_keep_their_number() {
    let scene = scene(json!({"entity": "hero"}), false);
    let inputs = log(240);
    let mut replay = Replay::new(&STILL, &scene, &inputs);
    let clouds = Backdrop { drift: [-1.5, 0.0], ..backdrop(0.5, true) };
    let places = |replay: &Replay<Walker>| {
        let seen = replay.world().seen(&VIEW);
        seen.copies(&clouds, Vec3::ZERO, Vec3::splat(4.0))
    };
    let before = places(&replay);
    replay.run_until(120);
    let after = places(&replay);
    let same = before.iter().filter_map(|(number, place)| {
        let (_, now) = after.iter().find(|(other, _)| other == number)?;
        Some(now.x - place.x)
    });
    let moved: Vec<f32> = same.collect();
    assert!(moved.len() >= 4 && moved.iter().all(|it| (it + 1.5).abs() < 1e-4), "{moved:?}");
}
