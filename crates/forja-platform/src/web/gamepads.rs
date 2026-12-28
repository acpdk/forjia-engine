use std::collections::BTreeMap;

use forja_schema::Forces;
use js_sys::{Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Gamepad, GamepadButton, GamepadMappingType};

use crate::pulse::{LENGTH_MS, Order, Pulse};
use crate::{Control, ControlState};

/// Names of SDL for the buttons of a gamepad in the order of a browser. Its triggers, the sixth and
/// the seventh, are axes for SDL.
const BUTTONS: [&str; 18] = [
    "a",
    "b",
    "x",
    "y",
    "leftshoulder",
    "rightshoulder",
    "",
    "",
    "back",
    "start",
    "leftstick",
    "rightstick",
    "dpup",
    "dpdown",
    "dpleft",
    "dpright",
    "guide",
    "touchpad",
];
const AXES: [&str; 4] = ["leftx", "lefty", "rightx", "righty"];
const TRIGGERS: [(usize, &str); 2] = [(6, "lefttrigger"), (7, "righttrigger")];

/// The gamepads and joysticks. A browser does not say when one moves, so they are looked at.
#[derive(Default)]
pub(crate) struct Gamepads(BTreeMap<u32, Seen>);

#[derive(Default)]
struct Seen {
    axes: Vec<f32>,
    buttons: Vec<bool>,
    rumble: Pulse,
}

impl Gamepads {
    /// Writes down what changed since the last time.
    pub(crate) fn poll(&mut self, state: &mut ControlState) {
        let connected = connected();
        let is_gone = |id: &u32| !connected.iter().any(|(connected, _)| connected == id);
        let gone: Vec<u32> = self.0.keys().copied().filter(is_gone).collect();
        for id in gone {
            self.0.remove(&id);
            state.remove_device(id);
        }
        for (id, pad) in connected {
            let seen = self.0.entry(id).or_default();
            let has_names = pad.mapping() == GamepadMappingType::Standard;
            let axes = pad.axes();
            let axes = axes.iter().map(|it| it.as_f64().unwrap_or_default() as f32);
            let buttons = pad.buttons();
            let buttons: Vec<_> =
                buttons.iter().filter_map(|it| it.dyn_into::<GamepadButton>().ok()).collect();
            let triggers = TRIGGERS.iter().filter(|_| has_names);
            let triggers =
                triggers.map(|(at, _)| buttons.get(*at).map_or(0.0, |it| it.value() as f32));
            let axes: Vec<f32> = axes
                .take(if has_names { AXES.len() } else { usize::MAX })
                .chain(triggers)
                .collect();
            for (index, value) in axes.iter().enumerate() {
                // At rest it says nothing, so that it does not hide another device.
                if seen.axes.get(index).copied().unwrap_or_default() != *value
                    && let Some(control) = axis(has_names, index)
                {
                    state.place(id, control, *value);
                }
            }
            seen.axes = axes;
            let buttons: Vec<bool> = buttons.iter().map(GamepadButton::pressed).collect();
            for (index, is_down) in buttons.iter().enumerate() {
                if seen.buttons.get(index).copied().unwrap_or_default() != *is_down
                    && let Some(control) = button(has_names, index)
                {
                    state.press(id, control, *is_down);
                }
            }
            seen.buttons = buttons;
        }
    }

    /// Makes every gamepad that can shake.
    pub(crate) fn feel(&mut self, forces: &Forces, now_ms: u64) {
        if self.0.is_empty() {
            return;
        }
        // Whole steps, as SDL has them.
        let level = (forces.rumble * f32::from(u16::MAX)) as u16;
        for (id, pad) in connected() {
            let Some(seen) = self.0.get_mut(&id) else { continue };
            match seen.rumble.set(level.into(), now_ms) {
                Order::Nothing => {}
                Order::Change | Order::Start => shake(&pad, f64::from(level) / f64::from(u16::MAX)),
                Order::Stop => shake(&pad, 0.0),
            }
        }
    }
}

/// With its number, counted from 1: 0 is the keyboard and the mouse.
fn connected() -> Vec<(u32, Gamepad)> {
    let pads = web_sys::window().and_then(|it| it.navigator().get_gamepads().ok());
    let pads = pads.iter().flat_map(js_sys::Array::iter);
    let pads = pads.filter_map(|it| it.dyn_into::<Gamepad>().ok()).filter(Gamepad::connected);
    pads.map(|it| (it.index().saturating_add(1), it)).collect()
}

fn axis(has_names: bool, index: usize) -> Option<Control> {
    if !has_names {
        return Some(Control::numbered("joystick", "axis", u8::try_from(index).ok()?));
    }
    let names = AXES.into_iter().chain(TRIGGERS.map(|it| it.1));
    names.skip(index).map(Control::gamepad).next()
}

fn button(has_names: bool, index: usize) -> Option<Control> {
    if !has_names {
        return Some(Control::numbered("joystick", "button", u8::try_from(index).ok()?));
    }
    BUTTONS.get(index).filter(|it| !it.is_empty()).map(|it| Control::gamepad(it))
}

/// Not every browser can, and it changes nothing when one refuses.
fn shake(pad: &Gamepad, strength: f64) {
    let try_it = || -> Result<(), JsValue> {
        let motor = Reflect::get(pad, &"vibrationActuator".into())?;
        let play = Reflect::get(&motor, &"playEffect".into())?.dyn_into::<js_sys::Function>()?;
        let effect = Object::new();
        for (name, value) in [
            ("duration", f64::from(LENGTH_MS)),
            ("strongMagnitude", strength),
            ("weakMagnitude", strength),
        ] {
            Reflect::set(&effect, &name.into(), &value.into())?;
        }
        play.call2(&motor, &"dual-rumble".into(), &effect).map(drop)
    };
    drop(try_it());
}
