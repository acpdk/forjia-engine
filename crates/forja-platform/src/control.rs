use crate::names::{GAMEPAD_AXES, GAMEPAD_BUTTONS, KEYS};

const MOUSE_BUTTONS: [&str; 5] = ["left", "middle", "right", "x1", "x2"];
const MOUSE_AXES: [&str; 3] = ["x", "y", "scroll"];
const POINTER_AXES: [&str; 2] = ["x", "y"];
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

    /// `name` is one of [`KEYS`].
    pub(crate) fn key(name: &str) -> Self {
        Self(format!("key:{name}"))
    }

    /// `number` is SDL's: 1 is left, 2 middle, 3 right.
    pub(crate) fn mouse_button(number: u8) -> Option<Self> {
        let name = MOUSE_BUTTONS.get(usize::from(number.checked_sub(1)?))?;
        Some(Self(format!("mouse:{name}")))
    }

    pub(crate) fn mouse_axes() -> [Self; 3] {
        MOUSE_AXES.map(|name| Self(format!("mouse:{name}")))
    }

    /// Where the pointer is in the picture.
    pub(crate) fn pointer_axes() -> [Self; 2] {
        POINTER_AXES.map(|name| Self(format!("pointer:{name}")))
    }

    /// What the left button of the mouse holds, and a finger on the picture.
    pub(crate) fn pointer_down() -> Self {
        Self("pointer:down".to_string())
    }

    /// `part` is one of [`GAMEPAD_AXES`] or [`GAMEPAD_BUTTONS`].
    pub(crate) fn gamepad(part: &str) -> Self {
        Self(format!("gamepad:{part}"))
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
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn hat(device: &str, index: u8) -> [Self; 4] {
        HAT_SIDES.map(|side| Self(format!("{device}:hat_{index}_{side}")))
    }

    /// The control with this name, or nothing when no device has it.
    pub(crate) fn parse(name: &str) -> Option<(Self, Shape)> {
        let (device, part) = name.split_once(':')?;
        let shape = match device {
            "key" => {
                let name = part.to_lowercase().replace(' ', "_");
                let is_known = KEYS.iter().any(|(key, _)| *key == name);
                return is_known.then(|| (Self::key(&name), Shape::Switch));
            }
            "mouse" if MOUSE_BUTTONS.contains(&part) => Shape::Switch,
            "mouse" if MOUSE_AXES.contains(&part) => Shape::Analog,
            "pointer" if POINTER_AXES.contains(&part) => Shape::Analog,
            "pointer" if part == "down" => Shape::Switch,
            "gamepad" if GAMEPAD_AXES.contains(&part) => Shape::Analog,
            "gamepad" if GAMEPAD_BUTTONS.contains(&part) => Shape::Switch,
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

    pub(crate) fn is_pointer(&self) -> bool {
        self.0.starts_with("pointer:")
    }

    /// Whether it counts what happened since the last tick instead of keeping a position.
    pub(crate) fn is_relative(&self) -> bool {
        Self::mouse_axes().contains(self)
    }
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
        let read = |name: &str| Control::parse(&format!("key:{name}")).map(|it| it.0);
        let wrong = KEYS.iter().filter(|(name, _)| read(name) != Some(Control::key(name)));
        assert_eq!(wrong.count(), 0);
    }

    #[test]
    fn knows_which_controls_exist() {
        for name in
            ["key:w", "key:Left Shift", "key:left_shift", "key:;", "mouse:x1", "pointer:down"]
        {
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
            "pointer:x",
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
            "pointer:left",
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
