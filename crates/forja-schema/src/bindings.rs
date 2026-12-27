use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::input::{Controls, check_names};
use crate::scene::check_format;
use crate::{Diagnostic, MAX_AXIS};

const DEVICES: [&str; 5] = ["key", "mouse", "gamepad", "wheel", "joystick"];
const MAX_DEADZONE: f32 = 0.95;

/// Which keys, buttons, sticks and wheels do what.
///
/// A control is `device:name`:
/// - `key:` and the name of the key on a US keyboard, such as `key:w`, `key:space`, `key:left`.
///   It means the place of the key, so WASD keeps its shape on every keyboard.
/// - `mouse:` and `left`, `right`, `middle`, `x1`, `x2`; as an axis `x`, `y` or `scroll`.
/// - `gamepad:` and `a`, `b`, `x`, `y`, `dpup`, `dpdown`, `dpleft`, `dpright`, `leftshoulder`,
///   `rightshoulder`, `leftstick`, `rightstick`, `start`, `back`; as an axis `leftx`, `lefty`,
///   `rightx`, `righty`, `lefttrigger`, `righttrigger`. The same on every brand; `a` is the lowest.
/// - `wheel:` for steering wheels and `joystick:` for any device that is not a gamepad, wheels
///   included, with `button_0`, `hat_0_up` or, as an axis, `axis_0`. The numbers depend on the
///   model; the `devices` command shows them.
///
/// An axis also works as an action with `+` or `-` before its name: `gamepad:-leftx`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bindings {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// For each action of the game, the controls that hold it.
    #[serde(default)]
    pub actions: BTreeMap<String, Vec<String>>,
    /// For each axis of the game, the controls that move it; the one furthest from rest decides.
    #[serde(default)]
    pub axes: BTreeMap<String, Vec<AxisBinding>>,
}

/// One way to move an axis.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum AxisBinding {
    /// Two controls that push it to -1 and to 1.
    Pair {
        /// Pushes it to -1.
        negative: String,
        /// Pushes it to 1.
        positive: String,
    },
    /// A control with a strength of its own.
    Analog {
        /// The control, such as `gamepad:leftx`.
        source: String,
        /// Swaps its two ends; many pedals need it.
        #[serde(default)]
        invert: bool,
        /// Reads -1 to 1 as 0 to 1, for the pedals of a wheel.
        #[serde(default)]
        pedal: bool,
        /// Share of the travel near rest that counts as 0; the rest still reaches 1.
        #[serde(default)]
        #[schemars(range(min = 0, max = 0.95))]
        deadzone: f32,
        /// Multiplies the result, such as the sensitivity of a mouse.
        #[serde(default = "one")]
        scale: f32,
    },
}

fn one() -> f32 {
    1.0
}

impl Bindings {
    /// Every rule these bindings break, given the controls the game understands.
    pub fn validate(&self, controls: &Controls) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, &mut found);
        check_names("action", "actions", self.actions.keys(), &controls.actions, &mut found);
        check_names("axis", "axes", self.axes.keys(), &controls.axes, &mut found);
        for name in &controls.actions {
            check_bound("actions", name, self.actions.get(*name).map(Vec::len), &mut found);
        }
        for name in &controls.axes {
            check_bound("axes", name, self.axes.get(*name).map(Vec::len), &mut found);
        }
        for (path, control) in self.controls() {
            if !control.split_once(':').is_some_and(|(device, _)| DEVICES.contains(&device)) {
                found.push(unknown_control(&path, control));
            }
        }
        for (name, list) in &self.axes {
            for (index, binding) in list.iter().enumerate() {
                binding.validate(&format!("axes.{name}[{index}]"), &mut found);
            }
        }
        found
    }

    /// Every control named here, with its place in the file.
    pub fn controls(&self) -> Vec<(String, &str)> {
        let place = |group, name, index| format!("{group}.{name}[{index}]");
        let actions = self.actions.iter().flat_map(|(name, list)| {
            let list = list.iter().enumerate();
            list.map(move |(index, control)| (place("actions", name, index), control.as_str()))
        });
        let axes = self.axes.iter().flat_map(|(name, list)| {
            list.iter().enumerate().flat_map(move |(index, binding)| {
                let controls = match binding {
                    AxisBinding::Pair { negative, positive } => vec![negative, positive],
                    AxisBinding::Analog { source, .. } => vec![source],
                };
                controls.into_iter().map(move |it| (place("axes", name, index), it.as_str()))
            })
        });
        actions.chain(axes).collect()
    }
}

impl AxisBinding {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let Self::Analog { deadzone, scale, .. } = self else { return };
        if !(0.0..=MAX_DEADZONE).contains(deadzone) {
            found.push(Diagnostic::new(
                "bad_deadzone",
                path,
                format!("{deadzone} is outside 0 to {MAX_DEADZONE}"),
                "Use 0.1 for a stick and 0 for a wheel.",
            ));
        }
        if scale.is_nan() || scale.abs() > MAX_AXIS {
            found.push(Diagnostic::new(
                "bad_scale",
                path,
                format!("{scale} is outside -{MAX_AXIS} to {MAX_AXIS}"),
                "Use 1 to leave the value as it is.",
            ));
        }
    }
}

/// The report for a control that does not exist.
pub fn unknown_control(path: &str, control: &str) -> Diagnostic {
    Diagnostic::new(
        "bad_control",
        path,
        format!("`{control}` is not a control that works here"),
        "Write `device:name`; the `schema bindings` command lists them.",
    )
}

fn check_bound(group: &str, name: &str, count: Option<usize>, found: &mut Vec<Diagnostic>) {
    if count.unwrap_or(0) == 0 {
        found.push(Diagnostic::new(
            "unbound",
            format!("{group}.{name}"),
            "nothing is bound to it, so a player cannot do it",
            "Add at least one control.",
        ));
    }
}
