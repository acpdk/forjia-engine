use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;

/// Most touch areas in one file; a person has ten fingers.
pub const MAX_TOUCH_AREAS: usize = 32;
/// Most letters on a touch area.
pub const MAX_TOUCH_LETTERS: usize = 12;
/// Smallest radius of a touch area: 4 mm on a phone 70 mm wide.
pub const MIN_TOUCH_RADIUS: f32 = 0.06;

/// A round area of a touch screen that works as a button or a stick. It keeps its size and its
/// distance to a corner whatever the shape of the screen, and avoids notches and rounded corners.
///
/// Distances are shares of the shorter side of the screen, so 0.5 is half of it. On an upright
/// phone the left and right corners are 1 apart. Where areas overlap, a finger takes the one whose
/// centre is nearest, counted in radii.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TouchArea {
    /// What it does.
    pub kind: TouchKind,
    /// The corner it is measured from.
    pub corner: Corner,
    /// Distance from the corner to its centre: across, then up or down. At least `radius`.
    pub offset: [f32; 2],
    /// Its radius, from 0.06. A stick reaches its end there.
    #[schemars(range(min = MIN_TOUCH_RADIUS, max = 0.5))]
    pub radius: f32,
    /// What it says, such as an icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<TouchLabel>,
}

/// Letters in the middle of a button, or on the knob of a stick, as large as fits.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TouchLabel {
    /// The letters. With a font of icons, the code of one, such as `\ue5cd`.
    #[schemars(length(max = MAX_TOUCH_LETTERS))]
    pub text: String,
    /// Their font, from `fonts` of the scene.
    pub font: String,
}

/// What a touch area does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TouchKind {
    /// Held while a finger that landed in it stays on the screen: `touch:name`.
    Button,
    /// Follows the finger that landed in it: `touch:name.x`, to the right, and `touch:name.y`,
    /// down, like the sticks of a gamepad.
    Stick,
}

/// A corner of the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs, reason = "the names say it")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// How a touch area looks now, in pixels of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct TouchMark {
    /// Its centre, from the upper left corner.
    pub centre: [f32; 2],
    /// Its radius.
    pub radius: f32,
    /// Where a stick is, from -1 to 1 to the right and down. Nothing for a button.
    pub knob: Option<[f32; 2]>,
    /// Whether a finger holds it.
    pub is_held: bool,
    /// What it says.
    pub label: Option<TouchLabel>,
}

impl TouchKind {
    /// The names of the controls of an area called `name`, without `touch:`.
    pub fn controls(self, name: &str) -> Vec<String> {
        match self {
            Self::Button => vec![name.to_string()],
            Self::Stick => vec![format!("{name}.x"), format!("{name}.y")],
        }
    }
}

impl TouchArea {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        // The far edge fits too: the screen is at least as long as its shorter side.
        let fits = |offset: &f32| (self.radius..=1.0 - self.radius).contains(offset);
        if self.radius < MIN_TOUCH_RADIUS || !self.offset.iter().all(fits) {
            found.push(Diagnostic::new(
                "bad_touch_area",
                path,
                format!(
                    "a radius of {} at {:?} is too small or leaves the screen",
                    self.radius, self.offset
                ),
                format!("Use a radius from {MIN_TOUCH_RADIUS} and an offset from it to 1 less it."),
            ));
        }
        let letters = self.label.as_ref().map_or(0, |it| it.text.chars().count());
        if letters > MAX_TOUCH_LETTERS {
            found.push(Diagnostic::new(
                "text_too_long",
                format!("{path}.label.text"),
                format!("{letters} letters, the limit is {MAX_TOUCH_LETTERS}"),
                "Use an icon or a short word.",
            ));
        }
    }
}

/// Every mistake in the touch areas; `used` are the controls that something is bound to.
pub(crate) fn check_touch(
    areas: &BTreeMap<String, TouchArea>,
    used: &[(String, &str)],
    found: &mut Vec<Diagnostic>,
) {
    if areas.len() > MAX_TOUCH_AREAS {
        found.push(Diagnostic::new(
            "too_many_touch_areas",
            "touch",
            format!("{} areas; the limit is {MAX_TOUCH_AREAS}", areas.len()),
            "Keep the ones a player can reach.",
        ));
        return;
    }
    for (name, area) in areas {
        let path = format!("touch.{name}");
        if name.is_empty() || !name.chars().all(|it| it.is_ascii_alphanumeric() || it == '_') {
            found.push(Diagnostic::new(
                "bad_touch_name",
                &path,
                "a name has only letters, digits and `_`",
                "Rename it, such as `jump`.",
            ));
        }
        area.validate(&path, found);
        // A stick may use only one of its two axes, such as to steer.
        let controls = area.kind.controls(name);
        let is_used = |control| used.iter().any(|(_, it)| touch_part(it) == Some(control));
        if !controls.iter().any(|it| is_used(it.as_str())) {
            found.push(Diagnostic::new(
                "unused_touch_area",
                &path,
                format!("nothing is bound to `touch:{}`", controls.join("` or `touch:")),
                "Bind it to an action or an axis, or remove the area.",
            ));
        }
    }
    let known: Vec<_> = areas.iter().flat_map(|(name, area)| area.kind.controls(name)).collect();
    for (path, control) in used {
        if touch_part(control).is_some_and(|part| !known.iter().any(|it| it == part)) {
            found.push(Diagnostic::new(
                "bad_control",
                path,
                format!("`{control}` is not an area of `touch`"),
                "Add the area. A button is `touch:name`; a stick is `touch:name.x` and `.y`.",
            ));
        }
    }
}

/// The part of a touch control after `touch:` and the side of the stick.
fn touch_part(control: &str) -> Option<&str> {
    let part = control.strip_prefix("touch:")?;
    Some(part.strip_prefix(['-', '+']).unwrap_or(part))
}
