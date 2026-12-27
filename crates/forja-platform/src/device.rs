#![allow(unsafe_code)]

use sdl3::gamepad::{Axis, Button, Gamepad};
use sdl3::joystick::{Joystick, JoystickId, JoystickType};
use sdl3::{GamepadSubsystem, JoystickSubsystem};
use serde::Serialize;

use crate::Control;

/// What kind of device it is, which decides the names of its controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    /// A controller with known buttons: `gamepad:a`.
    Gamepad,
    /// A steering wheel: `wheel:axis_0`, and also `joystick:axis_0`.
    Wheel,
    /// Anything else, such as a flight stick or separate pedals: `joystick:axis_0`.
    Joystick,
}

/// A connected device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Device {
    /// Name the device gives itself.
    pub name: String,
    /// What kind of device it is.
    pub kind: DeviceKind,
    /// Every control it has, as bindings write it.
    pub controls: Vec<String>,
    /// Why it cannot be used, when it could not be opened.
    pub problem: Option<String>,
}

/// SDL only reports a device while it is open, so these are kept until it is unplugged.
pub(crate) enum OpenDevice {
    Gamepad(Gamepad, String),
    Numbered(Joystick, DeviceKind),
    Refused(DeviceKind, String),
}

impl OpenDevice {
    pub(crate) fn open(
        joysticks: &JoystickSubsystem,
        gamepads: &GamepadSubsystem,
        id: JoystickId,
    ) -> Self {
        let kind = kind_of(gamepads, id);
        let opened = if kind == DeviceKind::Gamepad {
            // Sdl3 panics on a gamepad name that is not UTF-8; for a joystick it replaces the bytes.
            let name = joysticks.open(id).map(|joystick| joystick.name()).unwrap_or_default();
            let pad = gamepads.open(id).map_err(|error| error.to_string());
            pad.map(|pad| Self::Gamepad(pad, name))
        } else {
            let joystick = joysticks.open(id).map_err(|error| error.to_string());
            joystick.map(|joystick| Self::Numbered(joystick, kind))
        };
        opened.unwrap_or_else(|problem| Self::Refused(kind, problem))
    }

    /// `wheel` or `joystick`, for the devices whose controls have numbers.
    pub(crate) fn numbered_name(&self) -> Option<&'static str> {
        match self {
            Self::Numbered(_, DeviceKind::Wheel) => Some("wheel"),
            Self::Numbered(..) => Some("joystick"),
            Self::Gamepad(..) | Self::Refused(..) => None,
        }
    }

    pub(crate) fn describe(&self) -> Device {
        let (name, kind, controls, problem) = match self {
            Self::Gamepad(pad, name) => {
                (name.clone(), DeviceKind::Gamepad, gamepad_controls(pad), None)
            }
            Self::Numbered(joystick, kind) => {
                let device = self.numbered_name().unwrap_or_default();
                (joystick.name(), *kind, numbered_controls(joystick, device), None)
            }
            Self::Refused(kind, problem) => {
                (String::new(), *kind, Vec::new(), Some(problem.clone()))
            }
        };
        let controls = controls.iter().map(|control| control.name().to_string()).collect();
        Device { name, kind, controls, problem }
    }
}

/// SDL can also describe a wheel or a flight stick as a gamepad, which would hide its pedals.
fn kind_of(gamepads: &GamepadSubsystem, id: JoystickId) -> DeviceKind {
    // SAFETY: SDL is running, because `gamepads` keeps it so, and it accepts any number here.
    let raw = unsafe { sdl3_sys::joystick::SDL_GetJoystickTypeForID(id.into()) };
    match JoystickType::from_ll(raw) {
        JoystickType::Wheel => DeviceKind::Wheel,
        JoystickType::FlightStick | JoystickType::Throttle => DeviceKind::Joystick,
        _ if gamepads.is_gamepad(id) => DeviceKind::Gamepad,
        _ => DeviceKind::Joystick,
    }
}

fn gamepad_controls(pad: &Gamepad) -> Vec<Control> {
    let axes = (0..).map(sdl3_sys::gamepad::SDL_GamepadAxis).map_while(Axis::from_ll);
    let buttons = (0..).map(sdl3_sys::gamepad::SDL_GamepadButton).map_while(Button::from_ll);
    let axes = axes.filter(|axis| pad.has_axis(*axis)).map(Control::gamepad_axis);
    axes.chain(buttons.filter(|it| pad.has_button(*it)).map(Control::gamepad_button)).collect()
}

fn numbered_controls(joystick: &Joystick, device: &str) -> Vec<Control> {
    let indices = |count: u32| (0..=u8::MAX).zip(0..count).map(|(index, _)| index);
    let axes = indices(joystick.num_axes()).map(|it| Control::numbered(device, "axis", it));
    let buttons = indices(joystick.num_buttons()).map(|it| Control::numbered(device, "button", it));
    let hats = indices(joystick.num_hats()).flat_map(|it| Control::hat(device, it));
    axes.chain(buttons).chain(hats).collect()
}
