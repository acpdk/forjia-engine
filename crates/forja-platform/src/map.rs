use forja_schema::{
    AxisBinding, Bindings, Diagnostic, InputFrame, MAX_AXIS, limit, unknown_control,
};

use crate::control::Shape;
use crate::{Control, ControlState, TouchPad};

/// How far a stick must go to hold an action, from 0 to 1.
const HOLD_THRESHOLD: f32 = 0.5;

/// Control bindings whose controls all exist.
#[derive(Debug)]
pub struct ControlMap {
    actions: Vec<(String, Vec<Hold>)>,
    axes: Vec<(String, Vec<AxisSource>)>,
    touch: TouchPad,
    hides_mouse: bool,
}

/// What holds an action.
#[derive(Debug)]
enum Hold {
    Switch(Control),
    /// An axis pushed towards `sign`.
    Push {
        control: Control,
        sign: f32,
    },
}

#[derive(Debug)]
enum AxisSource {
    Pair { negative: Hold, positive: Hold },
    Analog { control: Control, invert: bool, pedal: bool, deadzone: f32, scale: f32 },
}

impl ControlMap {
    /// Finds every control the bindings name.
    ///
    /// # Errors
    /// One diagnostic for each control that no device has.
    pub fn new(bindings: &Bindings) -> Result<Self, Vec<Diagnostic>> {
        let mut found = Vec::new();
        let actions = bindings.actions.iter().map(|(name, list)| {
            let holds = list.iter().enumerate().filter_map(|(index, control)| {
                known(
                    Hold::parse(control),
                    &format!("actions.{name}[{index}]"),
                    control,
                    &mut found,
                )
            });
            (name.clone(), holds.collect())
        });
        let actions = actions.collect();
        let axes = bindings.axes.iter().map(|(name, list)| {
            let sources = list.iter().enumerate().filter_map(|(index, binding)| {
                AxisSource::new(binding, &format!("axes.{name}[{index}]"), &mut found)
            });
            (name.clone(), sources.collect())
        });
        let axes = axes.collect();
        limit(&mut found);
        if !found.is_empty() {
            return Err(found);
        }
        let hides_mouse = bindings.hides_mouse;
        let map = Self { actions, axes, touch: TouchPad::default(), hides_mouse };
        let uses_pointer = map.controls().any(Control::is_pointer);
        Ok(Self { touch: TouchPad::new(&bindings.touch, uses_pointer), ..map })
    }

    /// The buttons and sticks for a touch screen.
    pub fn touch_pad(&self) -> TouchPad {
        self.touch.clone()
    }

    /// Whether the game follows the movement of the mouse, so that the window should capture it.
    pub fn uses_mouse_motion(&self) -> bool {
        self.controls().any(Control::is_mouse_motion)
    }

    /// Whether the game draws its own pointer, so that the window should hide that of the system.
    pub fn hides_mouse(&self) -> bool {
        self.hides_mouse
    }

    /// Whether the game uses the Escape key, which otherwise closes the window.
    pub fn uses_escape(&self) -> bool {
        self.controls().any(|control| *control == Control::key("escape"))
    }

    fn controls(&self) -> impl Iterator<Item = &Control> {
        let holds = self.actions.iter().flat_map(|(_, holds)| holds.iter().map(Hold::control));
        let sources = self.axes.iter().flat_map(|(_, sources)| sources);
        let axes = sources.flat_map(|source| match source {
            AxisSource::Pair { negative, positive } => {
                vec![negative.control(), positive.control()]
            }
            AxisSource::Analog { control, .. } => vec![control],
        });
        holds.chain(axes)
    }

    /// What the player does in this tick. Presses and mouse travel start from zero for the next.
    pub fn read(&self, state: &mut ControlState) -> InputFrame {
        let held = self.actions.iter().filter(|(_, holds)| holds.iter().any(|it| it.is_on(state)));
        let axes = self.axes.iter().filter_map(|(name, sources)| {
            let values = sources.iter().flat_map(|source| source.values(state));
            let value = values.max_by(|a, b| a.abs().total_cmp(&b.abs()))?;
            (value != 0.0).then(|| (name.clone(), value.clamp(-MAX_AXIS, MAX_AXIS)))
        });
        let frame = InputFrame {
            actions: held.map(|(name, _)| name.clone()).collect(),
            axes: axes.collect(),
        };
        state.begin_tick();
        frame
    }
}

impl Hold {
    /// `key:w`, or an axis with the side that counts: `gamepad:-leftx`.
    fn parse(name: &str) -> Option<Self> {
        let (device, part) = name.split_once(':')?;
        let side = [("-", -1.0), ("+", 1.0)]
            .into_iter()
            .find_map(|(mark, sign)| Some((part.strip_prefix(mark)?, sign)))
            .filter(|(axis, _)| !axis.is_empty());
        match side {
            Some((axis, sign)) if device != "key" => {
                let (control, shape) = Control::parse(&format!("{device}:{axis}"))?;
                (shape == Shape::Analog).then_some(Self::Push { control, sign })
            }
            _ => {
                let (control, shape) = Control::parse(name)?;
                (shape == Shape::Switch).then_some(Self::Switch(control))
            }
        }
    }

    fn control(&self) -> &Control {
        match self {
            Self::Switch(control) | Self::Push { control, .. } => control,
        }
    }

    fn is_on(&self, state: &ControlState) -> bool {
        match self {
            Self::Switch(control) => state.is_down(control),
            Self::Push { control, sign } => state.passed(control, *sign, HOLD_THRESHOLD),
        }
    }
}

impl AxisSource {
    fn new(binding: &AxisBinding, path: &str, found: &mut Vec<Diagnostic>) -> Option<Self> {
        match binding {
            AxisBinding::Pair { negative, positive } => {
                let negative = known(Hold::parse(negative), path, negative, found);
                let positive = known(Hold::parse(positive), path, positive, found);
                Some(Self::Pair { negative: negative?, positive: positive? })
            }
            AxisBinding::Analog { source, invert, pedal, deadzone, scale } => {
                let control = Control::parse(source).filter(|(_, shape)| *shape == Shape::Analog);
                Some(Self::Analog {
                    control: known(control, path, source, found)?.0,
                    invert: *invert,
                    pedal: *pedal,
                    deadzone: *deadzone,
                    scale: *scale,
                })
            }
        }
    }

    /// The value on each device, so that a pedal at rest never hides another one.
    fn values(&self, state: &ControlState) -> Vec<f32> {
        match self {
            Self::Pair { negative, positive } => {
                let [negative, positive] =
                    [negative, positive].map(|hold| f32::from(u8::from(hold.is_on(state))));
                vec![positive - negative]
            }
            Self::Analog { control, invert, pedal, deadzone, scale } => {
                let read = |value: f32| {
                    let value = if *invert { -value } else { value };
                    let value = if *pedal { f32::midpoint(value, 1.0) } else { value };
                    past_deadzone(value, *deadzone) * scale
                };
                state.values(control).map(read).collect()
            }
        }
    }
}

/// Counts the travel from the edge of the dead zone, so that small movements stay possible.
fn past_deadzone(value: f32, deadzone: f32) -> f32 {
    if deadzone <= 0.0 {
        return value;
    }
    ((value.abs() - deadzone) / (1.0 - deadzone)).max(0.0).copysign(value)
}

fn known<T>(it: Option<T>, path: &str, name: &str, found: &mut Vec<Diagnostic>) -> Option<T> {
    if it.is_none() {
        found.push(unknown_control(path, name));
    }
    it
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "map_tests.rs"]
mod tests;
