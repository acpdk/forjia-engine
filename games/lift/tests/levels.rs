//! Both levels play the same on every computer and in both build profiles.
#![allow(clippy::unwrap_used)]

use forja_core::{Game, Replay, Status, controls_of, first_divergence};
use forja_schema::{InputLog, InputSpan, Scene, parse_bindings, parse_input_log, parse_scene};
use lift::{Climb, Climber};

const FLAT: &str = include_str!("../scenes/flat.json");
const FULL: &str = include_str!("../scenes/full.json");
const FLAT_WIN: &str = include_str!("../inputs/flat_win.json");
const FULL_WIN: &str = include_str!("../inputs/full_win.json");
/// Hashes change only when the rules, the example files, the physics or the simulation change.
const WINS: [(&str, &str, u64, u64, Climb); 2] = [
    (FLAT, FLAT_WIN, 637, 0xd446_a736_12d4_d5b2, Climb { jumps: 1, bumps: 3 }),
    (FULL, FULL_WIN, 659, 0xc57f_d43f_920e_75a4, Climb { jumps: 1, bumps: 5 }),
];

fn play(scene: &Scene, inputs: &InputLog) -> (Status, u64, Climb) {
    let mut replay = Replay::new(&Climber, scene, inputs);
    replay.run_until(u64::MAX);
    (replay.status(), replay.world().tick(), replay.world().state.clone())
}

fn holding(ticks: u64, actions: &[&str], x: f32) -> InputLog {
    let actions = actions.iter().map(ToString::to_string).collect();
    let span = InputSpan {
        from: 0,
        to: ticks,
        actions,
        axes: [("x".to_string(), x)].into(),
        menu_entry: None,
    };
    InputLog { format: 1, ticks, spans: vec![span] }
}

#[test]
fn the_example_inputs_win_with_the_recorded_result() {
    for (scene, inputs, tick, hash, state) in WINS {
        let scene = parse_scene(scene).unwrap();
        let inputs = parse_input_log(inputs, &controls_of::<Climber>()).unwrap();
        assert_eq!(Climber.check_scene(&scene), []);
        assert_eq!(play(&scene, &inputs), (Status::Won, tick, state));
        let mut replay = Replay::new(&Climber, &scene, &inputs);
        replay.run_until(u64::MAX);
        let found = replay.world().hash().unwrap();
        assert_eq!(found, hash, "{found:#018x}");
        assert_eq!(first_divergence(&Climber, &scene, &inputs).unwrap(), None);
    }
}

#[test]
fn walking_off_the_ground_loses() {
    for scene in [FLAT, FULL] {
        let scene = parse_scene(scene).unwrap();
        assert_eq!(play(&scene, &holding(900, &[], -1.0)).0, Status::Lost);
    }
}

#[test]
fn holding_the_button_jumps_again_only_after_landing() {
    for scene in [FLAT, FULL] {
        let scene = parse_scene(scene).unwrap();
        // A jump at 5 m/s lasts 1.02 s.
        let (status, _, state) = play(&scene, &holding(600, &["jump"], 0.0));
        assert_eq!((status, state.jumps), (Status::Playing, 5));
    }
}

#[test]
fn asks_for_what_the_scene_is_missing() {
    let mut scene = parse_scene(FLAT).unwrap();
    scene.entities.retain(|entity| entity.id != "goal");
    scene.entities.iter_mut().filter(|it| it.id == "lift").for_each(|it| it.physics = None);
    let found = Climber.check_scene(&scene);
    let ids: Vec<_> = ["goal", "lift"].map(|id| format!("`{id}`")).into();
    assert!(found.len() == 2 && found.iter().zip(&ids).all(|(one, id)| one.message.contains(id)));
}

#[test]
fn the_example_bindings_are_valid() {
    let text = include_str!("../bindings.json");
    assert_eq!(parse_bindings(text, &controls_of::<Climber>()).err(), None);
}
