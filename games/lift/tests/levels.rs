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
    (FLAT, FLAT_WIN, 646, 0x98c4_d176_ae43_d2c0, Climb { jumps: 1, bumps: 4 }),
    (FULL, FULL_WIN, 667, 0x338f_4289_6720_4d29, Climb { jumps: 1, bumps: 7 }),
];

fn play(scene: &Scene, inputs: &InputLog) -> (Status, u64, Climb) {
    let mut replay = Replay::new(&Climber, scene, inputs);
    replay.run_until(u64::MAX);
    (replay.status(), replay.world().tick(), replay.world().state.clone())
}

fn holding(ticks: u64, actions: &[&str], x: f32) -> InputLog {
    let actions = actions.iter().map(ToString::to_string).collect();
    let span =
        InputSpan { from: 0, to: ticks, player: 0, actions, axes: [("x".to_string(), x)].into() };
    InputLog { format: 1, ticks, players: None, spans: vec![span] }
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

/// Walking against the corner of the lift added to the jump of a `dynamic` capsule: 1.96 metres in
/// tick 38, and no jump at all from tick 46.
#[test]
fn a_jump_at_the_corner_of_the_lift_is_as_high_as_on_the_ground() {
    for scene in [FLAT, FULL] {
        let scene = parse_scene(scene).unwrap();
        for jump in 10..90 {
            let mut inputs = holding(200, &[], 1.0);
            let actions = ["jump".to_string()].into();
            inputs.spans.push(InputSpan {
                from: jump,
                to: jump + 1,
                player: 0,
                actions,
                axes: [].into(),
            });
            let mut replay = Replay::new(&Climber, &scene, &inputs);
            replay.run_until(jump);
            let start = replay.world().bodies["player"].position.y;
            replay.step();
            while replay.world().bodies["player"].velocity.y > 0.0 && replay.step() {}
            let height = replay.world().bodies["player"].position.y - start;
            assert!((height - 1.25).abs() < 0.02, "{height} metres, jumping in tick {jump}");
        }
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
