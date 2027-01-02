use super::*;
use crate::state::KEYBOARD_AND_MOUSE;

const FIRST: u32 = 1;
const SECOND: u32 = 2;

fn control(name: &str) -> Control {
    Control::parse(name).unwrap().0
}

fn holding(controls: &[&str]) -> ControlMap {
    let list = controls.iter().map(ToString::to_string).collect();
    let actions = [("go".to_string(), list)].into();
    ControlMap::new(&Bindings { format: 1, actions, ..Bindings::default() }).unwrap()
}

fn moving(bindings: Vec<AxisBinding>) -> ControlMap {
    let axes = [("turn".to_string(), bindings)].into();
    ControlMap::new(&Bindings { format: 1, axes, ..Bindings::default() }).unwrap()
}

fn analog(source: &str, invert: bool, pedal: bool, deadzone: f32, scale: f32) -> AxisBinding {
    AxisBinding::Analog { source: source.to_string(), invert, pedal, deadzone, scale }
}

fn goes(map: &ControlMap, state: &mut ControlState) -> bool {
    map.read(state).actions.contains("go")
}

fn turn(map: &ControlMap, state: &mut ControlState) -> f32 {
    map.read(state).axes.get("turn").copied().unwrap_or(0.0)
}

#[test]
fn a_press_shorter_than_a_tick_counts_for_exactly_one_tick() {
    let (map, mut state) = (holding(&["key:space"]), ControlState::default());
    state.press(KEYBOARD_AND_MOUSE, control("key:space"), true);
    state.press(KEYBOARD_AND_MOUSE, control("key:space"), false);
    assert!(goes(&map, &mut state));
    assert!(!goes(&map, &mut state));
}

#[test]
fn a_held_button_lasts_until_every_device_releases_it_or_leaves() {
    let (map, mut state) = (holding(&["gamepad:a"]), ControlState::default());
    state.press(FIRST, control("gamepad:a"), true);
    state.press(SECOND, control("gamepad:a"), true);
    state.press(FIRST, control("gamepad:a"), false);
    assert!(goes(&map, &mut state) && goes(&map, &mut state));
    state.remove_device(SECOND);
    assert!(!goes(&map, &mut state));
}

#[test]
fn a_stick_holds_an_action_on_its_own_side_only() {
    let (map, mut state) = (holding(&["gamepad:-leftx"]), ControlState::default());
    for (value, expected) in [(-1.0, true), (-0.4, false), (1.0, false)] {
        state.place(FIRST, control("gamepad:leftx"), value);
        assert_eq!(goes(&map, &mut state), expected, "{value}");
    }
}

#[test]
fn the_furthest_source_decides_an_axis() {
    let keys = AxisBinding::Pair { negative: "key:a".into(), positive: "key:d".into() };
    let map = moving(vec![keys, analog("gamepad:leftx", false, false, 0.0, 1.0)]);
    let mut state = ControlState::default();
    state.place(FIRST, control("gamepad:leftx"), 0.25);
    assert_eq!(turn(&map, &mut state), 0.25);
    state.press(KEYBOARD_AND_MOUSE, control("key:a"), true);
    assert_eq!(turn(&map, &mut state), -1.0);
    state.press(KEYBOARD_AND_MOUSE, control("key:d"), true);
    assert_eq!(turn(&map, &mut state), 0.25);
}

#[test]
fn a_dead_zone_hides_noise_and_still_reaches_both_ends() {
    let map = moving(vec![analog("gamepad:leftx", false, false, 0.2, 1.0)]);
    let mut state = ControlState::default();
    for (value, expected) in [(0.1, 0.0), (-0.2, 0.0), (0.6, 0.5), (1.0, 1.0), (-1.0, -1.0)] {
        state.place(FIRST, control("gamepad:leftx"), value);
        assert!((turn(&map, &mut state) - expected).abs() < 1e-6, "{value}");
    }
}

#[test]
fn a_pedal_goes_from_0_to_1_and_rests_before_it_first_moves() {
    let map = moving(vec![analog("wheel:axis_2", true, true, 0.0, 1.0)]);
    let mut state = ControlState::default();
    assert_eq!(turn(&map, &mut state), 0.0);
    for (value, expected) in [(1.0, 0.0), (0.0, 0.5), (-1.0, 1.0)] {
        state.place(FIRST, control("wheel:axis_2"), value);
        assert_eq!(turn(&map, &mut state), expected);
    }
}

#[test]
fn mouse_travel_adds_up_within_a_tick_and_then_starts_again() {
    let map = moving(vec![analog("mouse:x", false, false, 0.0, 0.5)]);
    assert!(map.uses_mouse_motion() && !holding(&["mouse:left"]).uses_mouse_motion());
    let mut state = ControlState::default();
    state.push(control("mouse:x"), 3.0);
    state.push(control("mouse:x"), 5.0);
    assert_eq!(turn(&map, &mut state), 4.0);
    assert_eq!(turn(&map, &mut state), 0.0);
    state.push(control("mouse:x"), f32::MAX);
    assert_eq!(turn(&map, &mut state), MAX_AXIS / 2.0);
}

#[test]
fn a_wheel_answers_as_a_joystick_but_not_the_other_way_round() {
    let mut state = ControlState::default();
    state.press(FIRST, control("wheel:button_1"), true);
    state.press(FIRST, control("wheel:button_1"), false);
    assert!(goes(&holding(&["joystick:button_1"]), &mut state));
    state.press(FIRST, control("joystick:button_1"), true);
    assert!(!goes(&holding(&["wheel:button_1"]), &mut state));
}

#[test]
fn says_which_controls_do_not_exist() {
    let actions =
        [("go".to_string(), vec!["key:nothing".to_string(), "gamepad:leftx".to_string()])];
    let pair = AxisBinding::Pair { negative: "key:a".into(), positive: "key:-".into() };
    let axes = [("turn".to_string(), vec![analog("key:a", false, false, 0.0, 1.0), pair])];
    let bindings =
        Bindings { format: 1, actions: actions.into(), axes: axes.into(), ..Bindings::default() };
    let found = ControlMap::new(&bindings).unwrap_err();
    let paths: Vec<_> = found.iter().map(|found| found.path.as_str()).collect();
    assert_eq!(paths, ["actions.go[0]", "actions.go[1]", "axes.turn[0]"]);

    let actions = [("go".to_string(), vec!["key:nothing".to_string(); 60])].into();
    let bindings = Bindings { format: 1, actions, ..Bindings::default() };
    assert_eq!(ControlMap::new(&bindings).unwrap_err().len(), forja_schema::MAX_DIAGNOSTICS + 1);
}

#[test]
fn the_mouse_is_only_hidden_when_the_bindings_ask() {
    let bindings = Bindings { format: 1, hides_mouse: true, ..Bindings::default() };
    assert!(ControlMap::new(&bindings).unwrap().hides_mouse());
    assert!(!holding(&["pointer:down"]).hides_mouse());
}

#[test]
fn a_pedal_at_rest_never_hides_another_device() {
    let gas = moving(vec![analog("joystick:axis_0", true, true, 0.0, 1.0)]);
    let brake = holding(&["joystick:-axis_0"]);
    let mut state = ControlState::default();
    state.place(FIRST, control("joystick:axis_0"), 1.0);
    state.place(SECOND, control("wheel:axis_0"), -0.75);
    assert_eq!(turn(&gas, &mut state), 0.875);
    assert!(goes(&brake, &mut state));
}

#[test]
fn a_trigger_pulled_and_released_within_a_tick_counts_for_one_tick() {
    let (map, mut state) = (holding(&["gamepad:+righttrigger"]), ControlState::default());
    for value in [0.0, 1.0, 0.0] {
        state.place(FIRST, control("gamepad:righttrigger"), value);
    }
    assert!(goes(&map, &mut state));
    assert!(!goes(&map, &mut state));
}

#[test]
fn absurd_mouse_travel_stays_a_number() {
    let map = moving(vec![analog("mouse:x", false, false, 0.0, 0.0)]);
    let mut state = ControlState::default();
    for _ in 0..2 {
        state.push(control("mouse:x"), f32::MAX);
    }
    assert_eq!(turn(&map, &mut state), 0.0);
}

#[test]
fn a_watch_shows_a_short_press_and_the_whole_travel_of_an_axis() {
    let mut state = ControlState::default();
    state.press(FIRST, control("wheel:button_1"), true);
    state.press(FIRST, control("wheel:button_1"), false);
    for value in [0.0, 0.5, -0.25] {
        state.place(FIRST, control("wheel:axis_0"), value);
    }
    assert_eq!(
        state.moved(),
        [("wheel:axis_0", [-0.25, 0.5]), ("wheel:button_1", [0.0, 1.0])].into()
    );
}
