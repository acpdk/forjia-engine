//! Real SDL with virtual devices. SDL allows one thread per program, so this is a single test.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};

use forja_platform::{ControlMap, DeviceKind, Platform};
use forja_schema::{AxisBinding, Bindings};
use sdl3::event::{Event, WindowEvent};
use sdl3::gamepad::{Axis, Button};
use sdl3::joystick::{HatState, JoystickType, VirtualJoystickDescription};
use sdl3::mouse::MouseButton;

fn action(control: &str) -> (String, Vec<String>) {
    (control.to_string(), vec![control.to_string()])
}

fn axis(control: &str, pedal: bool) -> (String, Vec<AxisBinding>) {
    let source = control.to_string();
    let analog = AxisBinding::Analog { source, invert: pedal, pedal, deadzone: 0.0, scale: 1.0 };
    (control.to_string(), vec![analog])
}

#[test]
fn virtual_wheels_gamepads_and_joysticks_move_the_game_and_leave_nothing_held() {
    let mut platform = Platform::new().unwrap();
    let sdl = sdl3::init().unwrap();
    let joysticks = sdl.joystick().unwrap();
    let start = platform.devices().len();
    let describe =
        |name: &str, kind| VirtualJoystickDescription::new().name(name).joystick_type(kind);
    let pedals = [Axis::LeftX, Axis::LeftY, Axis::RightX];
    let wheel = describe("wheel", JoystickType::Wheel).with_axes(pedals).with_button(Button::East);
    let wheel = joysticks.attach_virtual_joystick(wheel.num_hats(1)).unwrap();
    let pad =
        describe("pad", JoystickType::Gamepad).with_axis(Axis::LeftX).with_button(Button::South);
    let pad = joysticks.attach_virtual_joystick(pad).unwrap();
    let stick = describe("stick", JoystickType::FlightStick).with_axis(Axis::LeftX);
    let stick = joysticks.attach_virtual_joystick(stick).unwrap();
    platform.poll();

    let devices = platform.devices();
    assert_eq!(devices.len(), start + 3);
    let device = |name: &str| devices.iter().find(|device| device.name == name).unwrap();
    assert_eq!(device("wheel").kind, DeviceKind::Wheel);
    assert_eq!(device("pad").kind, DeviceKind::Gamepad);
    assert_eq!(device("stick").kind, DeviceKind::Joystick);
    assert!(device("wheel").controls.contains(&"wheel:hat_0_left".to_string()));
    assert!(device("pad").controls.contains(&"gamepad:a".to_string()));

    let bindings = Bindings {
        format: 1,
        actions: [
            "wheel:button_1",
            "wheel:hat_0_up",
            "wheel:hat_0_left",
            "gamepad:a",
            "mouse:left",
        ]
        .map(action)
        .into(),
        axes: [
            axis("wheel:axis_0", false),
            axis("wheel:axis_2", true),
            axis("gamepad:leftx", false),
            axis("joystick:axis_0", false),
        ]
        .into(),
    };
    let map = ControlMap::new(&bindings).unwrap();
    let rest = map.read(platform.controls());
    assert!(rest.actions.is_empty() && rest.axes.is_empty(), "{rest:?}");

    let opened = [&wheel, &pad, &stick].map(|device| joysticks.open(device.id()).unwrap());
    opened[0].set_virtual_axis(0, i16::MIN).unwrap();
    opened[0].set_virtual_axis(2, i16::MIN).unwrap();
    opened[0].set_virtual_button(1, true).unwrap();
    opened[0].set_virtual_hat(0, HatState::LeftUp).unwrap();
    opened[1].set_virtual_axis(0, i16::MAX).unwrap();
    opened[1].set_virtual_button(0, true).unwrap();
    opened[2].set_virtual_axis(0, i16::MAX / 2).unwrap();
    let events = sdl.event().unwrap();
    let (timestamp, window_id) = (0, 0);
    let (which, mouse_btn, clicks, x, y) = (0, MouseButton::Left, 1, 0.0, 0.0);
    let press = Event::MouseButtonDown { timestamp, window_id, which, mouse_btn, clicks, x, y };
    events.push_event(press).unwrap();
    platform.poll();
    let frame = map.read(platform.controls());
    let names: BTreeSet<_> = bindings.actions.keys().cloned().collect();
    assert_eq!(frame.actions, names);
    let expected = [
        ("gamepad:leftx", 1.0),
        ("wheel:axis_0", -1.0),
        ("wheel:axis_2", 1.0),
        ("joystick:axis_0", -1.0),
    ];
    let expected: BTreeMap<_, _> = expected.map(|(name, value)| (name.to_string(), value)).into();
    assert_eq!(frame.axes, expected);

    // The mouse button is let go over another window, which SDL does not say.
    let win_event = WindowEvent::FocusLost;
    events.push_event(Event::Window { timestamp, window_id, win_event }).unwrap();
    platform.poll();
    let frame = map.read(platform.controls());
    assert_eq!(frame.actions.len(), names.len() - 1, "{frame:?}");
    assert!(!frame.actions.contains("mouse:left"));

    drop(opened);
    drop((wheel, pad, stick));
    platform.poll();
    assert_eq!(platform.devices().len(), start);
    let rest = map.read(platform.controls());
    assert!(rest.actions.is_empty() && rest.axes.is_empty(), "{rest:?}");
}
