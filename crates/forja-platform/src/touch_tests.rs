use super::*;

/// A phone on its side, with a notch of 100 on the left.
const PHONE: Screen =
    Screen { size: [2_000.0, 1_000.0], safe_from: [100.0, 0.0], safe_size: [1_900.0, 1_000.0] };
const FIRST: FingerId = (7, 1);
const SECOND: FingerId = (7, 2);

fn area(kind: TouchKind, corner: Corner, offset: [f32; 2]) -> TouchArea {
    TouchArea { kind, corner, offset, radius: 0.2 }
}

fn pad() -> (TouchPad, ControlState) {
    let areas = [
        ("jump".to_string(), area(TouchKind::Button, Corner::BottomRight, [0.3, 0.3])),
        ("move".to_string(), area(TouchKind::Stick, Corner::BottomLeft, [0.3, 0.3])),
    ];
    (TouchPad::new(&areas.into()), ControlState::default())
}

fn at(x: f32, y: f32) -> [f32; 2] {
    [x / 2_000.0, y / 1_000.0]
}

fn value(state: &ControlState, name: &str) -> f32 {
    state.values(&Control::touch(name)).next().unwrap_or(0.0)
}

#[test]
fn a_stick_follows_its_finger_from_the_free_part_of_the_screen() {
    let (mut pad, mut state) = pad();
    // Its centre is at 400, 700: the notch moves it.
    pad.land(FIRST, at(500.0, 700.0), PHONE, &mut state);
    assert!((value(&state, "move.x") - 0.5).abs() < 1e-3);
    assert!(value(&state, "move.y").abs() < 1e-3);
    pad.slide(FIRST, at(400.0, 100.0), PHONE, &mut state);
    assert!(value(&state, "move.x").abs() < 1e-3);
    assert!((value(&state, "move.y") + 1.0).abs() < 1e-3, "up is negative and never beyond 1");
    pad.lift(FIRST, &mut state);
    assert_eq!((value(&state, "move.x"), value(&state, "move.y")), (0.0, 0.0));
}

#[test]
fn a_second_finger_neither_moves_a_stick_nor_lets_go_a_button() {
    let (mut pad, mut state) = pad();
    pad.land(FIRST, at(600.0, 700.0), PHONE, &mut state);
    pad.land(SECOND, at(300.0, 700.0), PHONE, &mut state);
    assert!((value(&state, "move.x") - 1.0).abs() < 1e-3);
    pad.lift(SECOND, &mut state);
    assert!((value(&state, "move.x") - 1.0).abs() < 1e-3);
    pad.lift(FIRST, &mut state);

    pad.land(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    pad.land(SECOND, at(1_720.0, 700.0), PHONE, &mut state);
    pad.lift(FIRST, &mut state);
    state.begin_tick();
    assert!(state.is_down(&Control::touch("jump")));
    pad.lift(SECOND, &mut state);
    assert!(!state.is_down(&Control::touch("jump")));
}

#[test]
fn a_finger_only_works_where_it_landed() {
    let (mut pad, mut state) = pad();
    pad.land(FIRST, at(1_000.0, 100.0), PHONE, &mut state);
    pad.slide(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    assert!(state.moved().is_empty(), "it landed outside every area");
    pad.lift(FIRST, &mut state);

    pad.land(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    pad.slide(FIRST, at(400.0, 700.0), PHONE, &mut state);
    state.begin_tick();
    assert!(state.is_down(&Control::touch("jump")));
    pad.lift_all(&mut state);
    assert!(state.moved().is_empty());
    pad.slide(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    assert!(state.moved().is_empty(), "a forgotten finger holds nothing");
}

#[test]
fn a_tap_shorter_than_a_tick_counts_and_a_window_without_size_does_not_break() {
    let (mut pad, mut state) = pad();
    pad.land(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    pad.lift(FIRST, &mut state);
    assert!(state.is_down(&Control::touch("jump")));
    let nothing = Screen { size: [0.0; 2], safe_from: [0.0; 2], safe_size: [0.0; 2] };
    pad.land(FIRST, [0.5, 0.5], nothing, &mut state);
    assert!(value(&state, "move.x").is_finite() && value(&state, "move.y").is_finite());
}
