#![allow(unsafe_code)]

use forja_schema::Forces;
use sdl3::gamepad::{Axis, Button, Gamepad};
use sdl3::joystick::{Joystick, JoystickId, JoystickType};
use sdl3::{GamepadSubsystem, HapticSubsystem, JoystickSubsystem};
use serde::Serialize;

use crate::Control;
use crate::haptics::Haptics;
use crate::pulse::{LENGTH_MS, Order, Pulse};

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
    /// Forces it can make the player feel, as the game names them.
    pub forces: Vec<&'static str>,
    /// Why it cannot be used, when it could not be opened.
    pub problem: Option<String>,
}

/// SDL only reports a device while it is open, so these are kept until it is unplugged. Fields
/// close in this order: the motor before the device that has it.
pub(crate) struct OpenDevice {
    kind: DeviceKind,
    haptics: Option<Haptics>,
    rumble: Pulse,
    pad: Option<Gamepad>,
    joystick: Result<Joystick, String>,
}

/// The parts of SDL that open devices.
pub(crate) struct Subsystems {
    pub(crate) joysticks: JoystickSubsystem,
    pub(crate) gamepads: GamepadSubsystem,
    /// Missing on systems where SDL cannot move motors; everything else still works.
    pub(crate) haptics: Option<HapticSubsystem>,
}

impl OpenDevice {
    pub(crate) fn open(sdl: &Subsystems, id: JoystickId) -> Self {
        let kind = kind_of(&sdl.gamepads, id);
        let mut joystick = sdl.joysticks.open(id).map_err(|error| error.to_string());
        let mut pad = None;
        if kind == DeviceKind::Gamepad {
            match sdl.gamepads.open(id) {
                Ok(opened) => pad = Some(opened),
                Err(error) => joystick = Err(error.to_string()),
            }
        }
        // A gamepad shakes without this; opening its motor twice can make the two disagree.
        let has_motor = kind != DeviceKind::Gamepad;
        let haptics = sdl.haptics.as_ref().zip(joystick.as_ref().ok()).filter(|_| has_motor);
        let haptics = haptics.and_then(|(haptics, joystick)| Haptics::open(haptics, joystick));
        Self { kind, haptics, rumble: Pulse::default(), pad, joystick }
    }

    /// `wheel` or `joystick`, for the devices whose controls have numbers.
    pub(crate) fn numbered_name(&self) -> Option<&'static str> {
        match self.kind {
            DeviceKind::Wheel => Some("wheel"),
            DeviceKind::Joystick => Some("joystick"),
            DeviceKind::Gamepad => None,
        }
    }

    /// Makes the player feel `forces` until the next call, or for a moment without one.
    pub(crate) fn feel(&mut self, forces: &Forces, now_ms: u64) {
        if let Some(haptics) = &mut self.haptics {
            haptics.feel(forces, now_ms);
        }
        // Some wheels offer rumble too, but SDL would leave it on if the game stopped responding.
        let (DeviceKind::Gamepad, Ok(joystick)) = (self.kind, &mut self.joystick) else { return };
        let level = (forces.rumble * f32::from(u16::MAX)) as u16;
        match self.rumble.set(level.into(), now_ms) {
            Order::Nothing => {}
            // A device without rumble refuses, which changes nothing.
            Order::Change | Order::Start => _ = joystick.set_rumble(level, level, LENGTH_MS),
            Order::Stop => _ = joystick.set_rumble(0, 0, 0),
        }
    }

    pub(crate) fn describe(&self) -> Device {
        let (joystick, problem) = match &self.joystick {
            Ok(joystick) => (Some(joystick), None),
            Err(problem) => (None, Some(problem.clone())),
        };
        let controls = match (&self.pad, self.numbered_name(), joystick) {
            (Some(pad), _, _) => gamepad_controls(pad),
            (None, Some(device), Some(joystick)) => numbered_controls(joystick, device),
            _ => Vec::new(),
        };
        let forces = self.haptics.iter().flat_map(Haptics::names);
        let gamepad = joystick.filter(|_| self.kind == DeviceKind::Gamepad);
        // SAFETY: the joystick is open.
        let rumble = gamepad.filter(|joystick| unsafe { joystick.has_rumble() });
        Device {
            // Not the gamepad's own name: sdl3 panics when that is not UTF-8.
            name: joystick.map(Joystick::name).unwrap_or_default(),
            kind: self.kind,
            controls: controls.iter().map(|control| control.name().to_string()).collect(),
            forces: forces.chain(rumble.map(|_| "rumble")).collect(),
            problem,
        }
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
    let axes = axes.filter(|axis| pad.has_axis(*axis)).map(|it| Control::gamepad(&it.string()));
    axes.chain(buttons.filter(|it| pad.has_button(*it)).map(|it| Control::gamepad(&it.string())))
        .collect()
}

fn numbered_controls(joystick: &Joystick, device: &str) -> Vec<Control> {
    let indices = |count: u32| (0..=u8::MAX).zip(0..count).map(|(index, _)| index);
    let axes = indices(joystick.num_axes()).map(|it| Control::numbered(device, "axis", it));
    let buttons = indices(joystick.num_buttons()).map(|it| Control::numbered(device, "button", it));
    let hats = indices(joystick.num_hats()).flat_map(|it| Control::hat(device, it));
    axes.chain(buttons).chain(hats).collect()
}
