use sdl3::gamepad::{Axis, Button};
use sdl3::keyboard::Scancode;

/// SDL numbers keys below this.
const SCANCODE_COUNT: i32 = 512;
const MOUSE_BUTTONS: [&str; 5] = ["left", "middle", "right", "x1", "x2"];
const MOUSE_AXES: [&str; 3] = ["x", "y", "scroll"];
const HAT_SIDES: [&str; 4] = ["up", "right", "down", "left"];

/// The name of something a player can move, such as `key:w` or `wheel:axis_0`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Control(String);

/// Whether a control is held or not, or has a strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    Switch,
    Analog,
}

impl Control {
    /// The name, as bindings write it.
    pub fn name(&self) -> &str {
        &self.0
    }

    pub(crate) fn key(scancode: Scancode) -> Self {
        Self(format!("key:{}", key_name(scancode)))
    }

    /// `number` is SDL's: 1 is left, 2 middle, 3 right.
    pub(crate) fn mouse_button(number: u8) -> Option<Self> {
        let name = MOUSE_BUTTONS.get(usize::from(number.checked_sub(1)?))?;
        Some(Self(format!("mouse:{name}")))
    }

    pub(crate) fn mouse_axes() -> [Self; 3] {
        MOUSE_AXES.map(|name| Self(format!("mouse:{name}")))
    }

    pub(crate) fn gamepad_button(button: Button) -> Self {
        Self(format!("gamepad:{}", button.string()))
    }

    pub(crate) fn gamepad_axis(axis: Axis) -> Self {
        Self(format!("gamepad:{}", axis.string()))
    }

    /// `part` is the name of a touch button, or that of a stick with `.x` or `.y`.
    pub(crate) fn touch(part: &str) -> Self {
        Self(format!("touch:{part}"))
    }

    /// `device` is `wheel` or `joystick`; `part` is `button` or `axis`.
    pub(crate) fn numbered(device: &str, part: &str, index: u8) -> Self {
        Self(format!("{device}:{part}_{index}"))
    }

    /// The four sides of a hat, in the order up, right, down, left.
    pub(crate) fn hat(device: &str, index: u8) -> [Self; 4] {
        HAT_SIDES.map(|side| Self(format!("{device}:hat_{index}_{side}")))
    }

    /// The control with this name, or nothing when no device has it.
    pub(crate) fn parse(name: &str) -> Option<(Self, Shape)> {
        let (device, part) = name.split_once(':')?;
        let shape = match device {
            "key" => {
                let name = part.to_lowercase().replace(' ', "_");
                return Some((Self::key(key_named(&name)?), Shape::Switch));
            }
            "mouse" if MOUSE_BUTTONS.contains(&part) => Shape::Switch,
            "mouse" if MOUSE_AXES.contains(&part) => Shape::Analog,
            "gamepad" if Axis::from_string(part).is_some_and(|it| it.string() == part) => {
                Shape::Analog
            }
            "gamepad" if Button::from_string(part).is_some_and(|it| it.string() == part) => {
                Shape::Switch
            }
            "wheel" | "joystick" => numbered_shape(part)?,
            // Which areas exist is checked with the bindings that define them.
            // `touch:-move.x` is a side of a stick, for `Hold` to read.
            "touch" if part.starts_with(['-', '+']) => return None,
            "touch" if part.ends_with(".x") || part.ends_with(".y") => Shape::Analog,
            "touch" if !part.is_empty() => Shape::Switch,
            _ => return None,
        };
        Some((Self(name.to_string()), shape))
    }

    /// A wheel is also a joystick, so its controls answer to both names.
    pub(crate) fn on_wheel(&self) -> Option<Self> {
        Some(Self(format!("wheel:{}", self.0.strip_prefix("joystick:")?)))
    }

    pub(crate) fn is_mouse_motion(&self) -> bool {
        matches!(self.0.as_str(), "mouse:x" | "mouse:y")
    }

    /// Whether it counts what happened since the last tick instead of keeping a position.
    pub(crate) fn is_relative(&self) -> bool {
        Self::mouse_axes().contains(self)
    }
}

/// Sdl3's own search panics on names it has no key for, so this looks through the keys it has.
fn key_named(name: &str) -> Option<Scancode> {
    let keys = (0..SCANCODE_COUNT).filter_map(Scancode::from_i32);
    keys.filter(|_| !name.is_empty()).find(|key| key_name(*key) == name)
}

fn key_name(scancode: Scancode) -> String {
    scancode.name().to_lowercase().replace(' ', "_")
}

fn numbered_shape(part: &str) -> Option<Shape> {
    let (kind, rest) = part.split_once('_')?;
    let (index, side) =
        rest.split_once('_').map_or((rest, None), |(index, side)| (index, Some(side)));
    let number: u8 = index.parse().ok()?;
    // Only one spelling: `axis_01` and `axis_+1` would never match a device.
    if number.to_string() != index {
        return None;
    }
    match (kind, side) {
        ("axis", None) => Some(Shape::Analog),
        ("button", None) => Some(Shape::Switch),
        ("hat", Some(side)) if HAT_SIDES.contains(&side) => Some(Shape::Switch),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_name_that_reads_back_as_itself() {
        let named =
            (0..SCANCODE_COUNT).filter_map(Scancode::from_i32).filter(|it| !it.name().is_empty());
        let wrong: Vec<_> = named
            .map(|scancode| (Control::key(scancode), scancode))
            .filter(|(control, _)| {
                Control::parse(&control.0).map(|it| it.0) != Some(control.clone())
            })
            .collect();
        assert_eq!(wrong, []);
    }

    #[test]
    fn knows_which_controls_exist() {
        for name in ["key:w", "key:Left Shift", "key:left_shift", "key:;", "mouse:x1"] {
            assert_eq!(Control::parse(name).map(|it| it.1), Some(Shape::Switch), "{name}");
        }
        for name in
            ["gamepad:a", "gamepad:dpup", "wheel:button_255", "joystick:hat_0_up", "touch:jump"]
        {
            assert_eq!(Control::parse(name).map(|it| it.1), Some(Shape::Switch), "{name}");
        }
        for name in [
            "mouse:x",
            "mouse:scroll",
            "gamepad:leftx",
            "wheel:axis_0",
            "joystick:axis_9",
            "touch:move.x",
        ] {
            assert_eq!(Control::parse(name).map(|it| it.1), Some(Shape::Analog), "{name}");
        }
        for name in [
            "",
            "w",
            "key:",
            "key:nothing",
            "key:front",
            "mouse:6",
            "gamepad:axis_0",
            "wheel:axis_256",
            "wheel:axis_01",
            "wheel:axis_+1",
            "wheel:hat_0",
            "wheel:hat_0_north",
            "wheel:axis_0_up",
            "touch:",
            "touch:-move.x",
        ] {
            assert_eq!(Control::parse(name), None, "{name}");
        }
    }
}
