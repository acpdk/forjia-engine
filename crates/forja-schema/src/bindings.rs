use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::input::{Controls, check_names};
use crate::scene::check_format;
use crate::touch::check_touch;
use crate::unique::unique_names;
use crate::{Diagnostic, MAX_AXIS, TouchArea};

const DEVICES: [&str; 7] = ["key", "mouse", "pointer", "gamepad", "wheel", "joystick", "touch"];
/// Most controls in one file; each is looked up in every tick.
pub const MAX_CONTROLS: usize = 1_000;

const MAX_DEADZONE: f32 = 0.95;

/// Which keys, buttons, sticks and wheels do what.
///
/// A control is `device:name`:
/// - `key:` and the name of the key on a US keyboard, such as `key:w`, `key:space`, `key:left`.
///   It means the place of the key, so WASD keeps its shape on every keyboard.
/// - `mouse:` and `left`, `right`, `middle`, `x1`, `x2`; as an axis `x`, `y` or `scroll`.
/// - `pointer:x` and `pointer:y`, two axes that say where the mouse is in the picture, or the last finger
///   on it: from -1 to 1 to the right and down, 0 in the middle, and more over the black bars. They stay
///   when nothing moves. `pointer:down` is the left button of the mouse, or a finger on the screen outside
///   every area of `touch`. With `mouse:x` or `mouse:y` the mouse is captured and has no place.
/// - `gamepad:` and `a`, `b`, `x`, `y`, `dpup`, `dpdown`, `dpleft`, `dpright`, `leftshoulder`,
///   `rightshoulder`, `leftstick`, `rightstick`, `start`, `back`; as an axis `leftx`, `lefty`,
///   `rightx`, `righty`, `lefttrigger`, `righttrigger`. The same on every brand; `a` is the lowest.
///   The `devices` command shows the others a gamepad has, such as paddles.
/// - `wheel:` for steering wheels and `joystick:` for any device that is not a gamepad, wheels
///   included, with `button_0`, `hat_0_up` or, as an axis, `axis_0`. The numbers depend on the
///   model; the `devices` command shows them.
/// - `touch:` and the name of an area of `touch`: `touch:jump` for a button; as an axis
///   `touch:move.x` and `touch:move.y` for a stick.
///
/// An axis also works as an action with `+` or `-` before its name: `gamepad:-leftx`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bindings {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// For each action of the game, the controls that hold it.
    #[serde(default, deserialize_with = "unique_names")]
    pub actions: BTreeMap<String, Vec<String>>,
    /// For each axis of the game, the controls that move it; the one furthest from rest decides.
    #[serde(default, deserialize_with = "unique_names")]
    pub axes: BTreeMap<String, Vec<AxisBinding>>,
    /// Buttons and sticks on a touch screen, by name.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub touch: BTreeMap<String, TouchArea>,
    /// Hides the pointer of the system over the window, for a game that draws its own at `pointer:x` and
    /// `pointer:y`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hides_mouse: bool,
}

/// One way to move an axis.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(try_from = "AxisFields", into = "AxisFields")]
#[schemars(try_from = "AxisFields", into = "AxisFields")]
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
        /// Swaps its two ends.
        invert: bool,
        /// Reads -1 to 1 as 0 to 1.
        pedal: bool,
        /// Share of the travel near rest that counts as 0.
        deadzone: f32,
        /// Multiplies the result.
        scale: f32,
    },
}

/// One way to move an axis: either `source`, or `negative` and `positive`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
struct AxisFields {
    /// A control with a strength of its own, such as `gamepad:leftx`.
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    /// Without `source`: the control that pushes the axis to -1.
    #[serde(skip_serializing_if = "Option::is_none")]
    negative: Option<String>,
    /// Without `source`: the control that pushes the axis to 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    positive: Option<String>,
    /// With `source`: swaps its two ends; many pedals need it.
    #[serde(skip_serializing_if = "Option::is_none")]
    invert: Option<bool>,
    /// With `source`: reads -1 to 1 as 0 to 1, for the pedals of a wheel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pedal: Option<bool>,
    /// With `source`: share of the travel near rest that counts as 0, from 0 to 0.95; the rest
    /// still reaches 1. 0 when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    deadzone: Option<f32>,
    /// With `source`: multiplies the result, such as the sensitivity of a mouse. 1 when left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f32>,
}

impl TryFrom<AxisFields> for AxisBinding {
    type Error = &'static str;

    fn try_from(fields: AxisFields) -> Result<Self, Self::Error> {
        match fields {
            AxisFields { source: Some(source), negative: None, positive: None, .. } => {
                Ok(Self::Analog {
                    source,
                    invert: fields.invert.unwrap_or(false),
                    pedal: fields.pedal.unwrap_or(false),
                    deadzone: fields.deadzone.unwrap_or(0.0),
                    scale: fields.scale.unwrap_or(1.0),
                })
            }
            AxisFields {
                source: None,
                negative: Some(negative),
                positive: Some(positive),
                invert: None,
                pedal: None,
                deadzone: None,
                scale: None,
            } => Ok(Self::Pair { negative, positive }),
            _ => Err("write `source` and its options, or only `negative` and `positive`"),
        }
    }
}

impl From<AxisBinding> for AxisFields {
    fn from(binding: AxisBinding) -> Self {
        match binding {
            AxisBinding::Pair { negative, positive } => {
                Self { negative: Some(negative), positive: Some(positive), ..Self::default() }
            }
            AxisBinding::Analog { source, invert, pedal, deadzone, scale } => Self {
                source: Some(source),
                invert: Some(invert),
                pedal: Some(pedal),
                deadzone: Some(deadzone),
                scale: Some(scale),
                ..Self::default()
            },
        }
    }
}

impl Bindings {
    /// Every rule these bindings break, given the controls the game understands.
    pub fn validate(&self, controls: &Controls) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        let actions = self.actions.values().map(Vec::len);
        let count = actions.chain(self.axes.values().map(Vec::len)).sum::<usize>();
        if count > MAX_CONTROLS {
            found.push(Diagnostic::new(
                "too_many_controls",
                ".",
                format!("{count} controls; the limit is {MAX_CONTROLS}"),
                "Keep the ones a player would use.",
            ));
            return found;
        }
        check_format(self.format, crate::FORMAT_VERSION, &mut found);
        check_names("action", "actions", self.actions.keys(), &controls.actions, &mut found);
        check_names("axis", "axes", self.axes.keys(), &controls.axes, &mut found);
        for name in &controls.actions {
            check_bound("actions", name, self.actions.get(*name).map(Vec::len), &mut found);
        }
        for name in &controls.axes {
            check_bound("axes", name, self.axes.get(*name).map(Vec::len), &mut found);
        }
        let used = self.controls();
        for (path, control) in &used {
            if !control.split_once(':').is_some_and(|(device, _)| DEVICES.contains(&device)) {
                found.push(unknown_control(path, control));
            }
        }
        check_touch(&self.touch, &used, &mut found);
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
