use super::*;

/// A phone on its side, with a notch of 100 on the left.
const PHONE: Screen = Screen {
    size: [2_000.0, 1_000.0],
    safe_from: [100.0, 0.0],
    safe_size: [1_900.0, 1_000.0],
    picture: [0.5, 1.0],
};
const FIRST: FingerId = (7, 1);
const SECOND: FingerId = (7, 2);

fn area(kind: TouchKind, corner: Corner, offset: [f32; 2]) -> TouchArea {
    TouchArea { kind, corner, offset, radius: 0.2, label: None }
}

fn pad() -> (TouchPad, ControlState) {
    let areas = [
        ("jump".to_string(), area(TouchKind::Button, Corner::BottomRight, [0.3, 0.3])),
        ("move".to_string(), area(TouchKind::Stick, Corner::BottomLeft, [0.3, 0.3])),
    ];
    (TouchPad::new(&areas.into(), false), ControlState::default())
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
fn a_thumb_that_lands_beside_a_stick_takes_it_and_beside_a_button_does_not() {
    let (mut pad, mut state) = pad();
    // Both have a radius of 200: the stick is at 400, 700 and the button at 1700, 700.
    pad.land(FIRST, at(690.0, 700.0), PHONE, &mut state);
    assert!((value(&state, "move.x") - 1.0).abs() < 1e-3);
    pad.lift(FIRST, &mut state);
    pad.land(FIRST, at(710.0, 700.0), PHONE, &mut state);
    assert!(value(&state, "move.x").abs() < 1e-3);
    pad.land(SECOND, at(1_490.0, 700.0), PHONE, &mut state);
    assert!(!state.is_down(&Control::touch("jump")));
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
    pad.land(SECOND, at(400.0, 700.0), PHONE, &mut state);
    pad.lift_all(&mut state);
    assert!(state.moved().is_empty());
    pad.slide(SECOND, at(500.0, 700.0), PHONE, &mut state);
    assert!(state.moved().is_empty(), "a forgotten finger holds nothing");
}

#[test]
fn every_corner_is_measured_from_the_free_part_of_an_upright_screen() {
    let upright = Screen {
        size: [1_000.0, 2_000.0],
        safe_size: [1_000.0, 1_800.0],
        safe_from: [0.0, 100.0],
        picture: [1.0; 2],
    };
    for (corner, centre) in [
        (Corner::TopLeft, [300.0, 400.0]),
        (Corner::TopRight, [700.0, 400.0]),
        (Corner::BottomLeft, [300.0, 1_600.0]),
        (Corner::BottomRight, [700.0, 1_600.0]),
    ] {
        let [x, y] = upright.radii_to(
            &area(TouchKind::Stick, corner, [0.3, 0.3]),
            [(centre[0] + 200.0) / 1_000.0, centre[1] / 2_000.0],
        );
        assert!((x - 1.0).abs() < 1e-3 && y.abs() < 1e-3, "{corner:?}: {x}, {y}");
    }
}

#[test]
fn a_finger_between_two_areas_takes_the_nearest() {
    let areas = [
        ("far".to_string(), area(TouchKind::Button, Corner::TopLeft, [0.3, 0.3])),
        ("near".to_string(), area(TouchKind::Button, Corner::TopLeft, [0.5, 0.3])),
    ];
    let (mut pad, mut state) = (TouchPad::new(&areas.into(), false), ControlState::default());
    pad.land(FIRST, at(550.0, 300.0), PHONE, &mut state);
    assert_eq!(state.moved().into_keys().collect::<Vec<_>>(), ["touch:near"]);
}

#[test]
fn a_button_let_go_within_a_tick_is_not_held_in_it() {
    let (mut pad, mut state) = pad();
    pad.land(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    state.begin_tick();
    pad.slide(FIRST, at(1_701.0, 700.0), PHONE, &mut state);
    pad.lift(FIRST, &mut state);
    assert!(!state.is_down(&Control::touch("jump")));
}

#[test]
fn a_tap_shorter_than_a_tick_counts_and_a_window_without_size_does_not_break() {
    let (mut pad, mut state) = pad();
    pad.land(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    pad.lift(FIRST, &mut state);
    assert!(state.is_down(&Control::touch("jump")));
    pad.land(FIRST, at(400.0, 700.0), PHONE, &mut state);
    for size in [[0.0, 0.0], [2_000.0, 0.0]] {
        let nothing = Screen { size, safe_from: [0.0; 2], safe_size: size, picture: [1.0; 2] };
        pad.slide(FIRST, [0.5, 0.5], nothing, &mut state);
        assert!(value(&state, "move.x").is_finite() && value(&state, "move.y").is_finite());
    }
}

#[test]
fn marks_are_where_fingers_work_and_show_what_they_do() {
    let (mut pad, mut state) = pad();
    pad.land(FIRST, at(500.0, 700.0), PHONE, &mut state);
    let marks = pad.marks(PHONE, 2.0, &state);
    let [jump, stick] = &marks[..] else { panic!("{marks:?}") };
    let near = |found: [f32; 2], expected: [f32; 2]| {
        assert!(length(found[0] - expected[0], found[1] - expected[1]) < 1e-2, "{found:?}");
    };
    near(jump.centre, [3_400.0, 1_400.0]);
    assert_eq!((jump.knob, jump.is_held), (None, false));
    near(stick.centre, [800.0, 1_400.0]);
    near([stick.radius, 0.0], [400.0, 0.0]);
    near(stick.knob.unwrap(), [0.5, 0.0]);
    assert!(stick.is_held);

    pad.lift(FIRST, &mut state);
    let marks = pad.marks(PHONE, 2.0, &state);
    assert_eq!((marks[1].knob, marks[1].is_held), (Some([0.0; 2]), false));

    // A picture is a screen without notches.
    let at_rest = pad.marks_at_rest(1_000, 500);
    near(at_rest[1].centre, [150.0, 350.0]);
    assert_eq!((at_rest[1].knob, at_rest[1].is_held), (Some([0.0; 2]), false));
}

fn pointer(state: &ControlState) -> ([f32; 2], bool) {
    let place = Control::pointer_axes().map(|it| state.values(&it).next().unwrap_or(0.0));
    (place, state.is_down(&Control::pointer_down()))
}

#[test]
fn a_finger_outside_every_area_is_the_pointer_in_the_picture() {
    let (mut pad, mut state) = pad();
    pad.has_pointer = true;
    // The picture goes from 500 to 1,500 across.
    pad.land(FIRST, at(1_250.0, 250.0), PHONE, &mut state);
    assert_eq!(pointer(&state), ([0.5, -0.5], true));
    pad.land(SECOND, at(1_000.0, 200.0), PHONE, &mut state);
    pad.slide(SECOND, at(900.0, 200.0), PHONE, &mut state);
    assert_eq!(pointer(&state), ([0.5, -0.5], true), "only the first finger moves it");
    pad.slide(FIRST, at(1_000.0, 500.0), PHONE, &mut state);
    pad.lift(FIRST, &mut state);
    state.begin_tick();
    assert_eq!(pointer(&state), ([0.0, 0.0], false));
    assert_eq!(value(&state, "move.x"), 0.0);
    pad.land(FIRST, at(2_000.0, 0.0), PHONE, &mut state);
    pad.lift_all(&mut state);
    state.begin_tick();
    assert_eq!(pointer(&state), ([2.0, -1.0], false), "it stays, over the black bar too");
}

#[test]
fn a_finger_on_a_button_is_not_the_pointer_and_a_game_without_it_has_none() {
    let (mut pad, mut state) = pad();
    pad.has_pointer = true;
    pad.land(FIRST, at(1_700.0, 700.0), PHONE, &mut state);
    assert_eq!(pointer(&state), ([0.0, 0.0], false));
    let mut without = TouchPad::new(&BTreeMap::new(), false);
    assert!(without.is_empty() && !TouchPad::new(&BTreeMap::new(), true).is_empty());
    without.land(SECOND, at(1_250.0, 250.0), PHONE, &mut state);
    assert_eq!(pointer(&state), ([0.0, 0.0], false));
}
