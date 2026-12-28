use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{MAX_COORDINATE, check_color, check_name};
use crate::{Diagnostic, Scene};

/// Most fonts of one scene.
pub(crate) const MAX_FONTS: usize = 16;
/// Most texts of one scene.
pub(crate) const MAX_TEXTS: usize = 256;
/// Most letters of a text of a scene.
pub(crate) const MAX_LETTERS: usize = 2_000;
/// Largest height of a line, and largest distance from its place.
pub(crate) const MAX_SHARE: f32 = 2.0;

/// Letters over the picture, such as points, a warning or a menu. Nothing hides or lights them.
///
/// Distances and sizes are shares of the shorter side of the picture, so 0.5 is half of it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Text {
    /// What it says. `\n` starts another line.
    #[schemars(length(max = MAX_LETTERS))]
    pub text: String,
    /// Its font, from `fonts`.
    pub font: String,
    /// The place of the picture where it is. Its lines are aligned to that side too.
    pub place: TextPlace,
    /// Distance from that place, across and then up or down, towards the middle of the picture.
    /// In the middle it goes to the right and down.
    #[serde(default)]
    #[schemars(inner(range(min = -MAX_SHARE, max = MAX_SHARE)))]
    pub offset: [f32; 2],
    /// Height of a line, from the top of the tallest letters to the bottom of the lowest: 0.05 is
    /// easy to read.
    #[schemars(range(min = 0, max = MAX_SHARE))]
    pub size: f32,
    /// Its colour.
    #[serde(default = "white")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: [f32; 3],
    /// Colour of a line around each letter, so that it is read over anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(inner(range(min = 0, max = 1))))]
    pub outline: Option<[f32; 3]>,
}

/// Letters on an entity or above it. What is in front hides them.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Label {
    /// What it says. `\n` starts another line.
    #[schemars(length(max = MAX_LETTERS))]
    pub text: String,
    /// Its font, from `fonts`.
    pub font: String,
    /// Where it is.
    #[serde(default)]
    pub place: LabelPlace,
    /// Height of a line in metres, from the top of the tallest letters to the bottom of the lowest.
    #[schemars(range(min = 0, max = MAX_COORDINATE))]
    pub size: f32,
    /// Its colour. The one of the entity does not change it.
    #[serde(default = "white")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: [f32; 3],
    /// Colour of a line around each letter, so that it is read over anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(inner(range(min = 0, max = 1))))]
    pub outline: Option<[f32; 3]>,
}

/// Where the letters of an entity are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LabelPlace {
    /// In the middle of the side of its box that looks at +z before it turns, as painted there: they
    /// turn with it and the light of the scene falls on them.
    #[default]
    Front,
    /// Over its box, always towards the camera and without light or shadow, as a name.
    Above,
}

/// A place of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs, reason = "the names say it")]
pub enum TextPlace {
    TopLeft,
    Top,
    TopRight,
    Left,
    Middle,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

/// A box of the picture, placed as a text is. Lengths are shares of its shorter side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    /// The place of the picture where it is. That side of the box is there too.
    pub place: TextPlace,
    /// Distance from that place, as in a text.
    pub offset: [f32; 2],
    /// Its width and height.
    pub size: [f32; 2],
}

impl Area {
    /// The upper left corner, and the width and height, in the pixels of a picture of some width
    /// and height.
    pub fn pixels(&self, picture: [f32; 2]) -> [[f32; 2]; 2] {
        let point = self.place.pixels(self.offset, picture);
        let shares = self.place.shares();
        let shorter = picture[0].min(picture[1]);
        let size = self.size.map(|side| side * shorter);
        [[point[0] - shares[0] * size[0], point[1] - shares[1] * size[1]], size]
    }
}

fn white() -> [f32; 3] {
    [1.0; 3]
}

impl TextPlace {
    /// Where it is, from 0 to 1, to the right and down.
    pub fn shares(self) -> [f32; 2] {
        let across = match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => 0.0,
            Self::Top | Self::Middle | Self::Bottom => 0.5,
            Self::TopRight | Self::Right | Self::BottomRight => 1.0,
        };
        let down = match self {
            Self::TopLeft | Self::Top | Self::TopRight => 0.0,
            Self::Left | Self::Middle | Self::Right => 0.5,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => 1.0,
        };
        [across, down]
    }

    /// The pixel at `offset` from it, to the right and down, in a picture of some width and height.
    pub fn pixels(self, [x, y]: [f32; 2], [width, height]: [f32; 2]) -> [f32; 2] {
        let shorter = width.min(height);
        let inwards = |share: f32| if share > 0.5 { -shorter } else { shorter };
        let [across, down] = self.shares();
        [across * width + x * inwards(across), down * height + y * inwards(down)]
    }
}

impl Scene {
    pub(crate) fn check_texts(&self, found: &mut Vec<Diagnostic>) {
        let counts =
            [("fonts", self.fonts.len(), MAX_FONTS), ("texts", self.texts.len(), MAX_TEXTS)];
        for (field, count, most) in counts {
            if count > most {
                found.push(Diagnostic::new(
                    "too_many_texts",
                    field,
                    format!("{count} {field}, the limit is {most}"),
                    "Keep only the ones this level uses.",
                ));
                return;
            }
        }
        self.fonts.keys().for_each(|name| check_name("fonts", name, found));
        for (name, text) in &self.texts {
            check_name("texts", name, found);
            text.validate(&format!("texts.{name}"), &self.fonts, found);
        }
        for (index, entity) in self.entities.iter().enumerate() {
            if let Some(label) = &entity.label {
                label.validate(&format!("entities[{index}].label"), &self.fonts, found);
            }
        }
    }
}

/// Checks how letters look.
pub(crate) fn check_style(
    path: &str,
    (font, fonts): (&str, &BTreeMap<String, String>),
    (color, outline): ([f32; 3], Option<[f32; 3]>),
    found: &mut Vec<Diagnostic>,
) {
    check_color(&format!("{path}.color"), color, found);
    check_color(&format!("{path}.outline"), outline.unwrap_or_default(), found);
    if !fonts.contains_key(font) {
        found.push(Diagnostic::new(
            "unknown_font",
            format!("{path}.font"),
            format!("`fonts` has no `{font}`"),
            "Add it to `fonts` with its file, or use a name from there.",
        ));
    }
}

pub(crate) fn check_length(path: String, text: &str, found: &mut Vec<Diagnostic>) {
    let letters = text.chars().count();
    if letters > MAX_LETTERS {
        found.push(Diagnostic::new(
            "text_too_long",
            path,
            format!("{letters} letters, the limit is {MAX_LETTERS}"),
            "Show less at once.",
        ));
    }
}

impl Label {
    fn validate(&self, path: &str, fonts: &BTreeMap<String, String>, found: &mut Vec<Diagnostic>) {
        check_style(path, (&self.font, fonts), (self.color, self.outline), found);
        check_length(format!("{path}.text"), &self.text, found);
        if !(self.size > 0.0 && self.size <= MAX_COORDINATE) {
            found.push(Diagnostic::new(
                "bad_text",
                format!("{path}.size"),
                format!("`size` goes above 0 and up to {MAX_COORDINATE}"),
                "Use the height of a line in metres, such as 0.2.",
            ));
        }
    }
}

impl Text {
    fn validate(&self, path: &str, fonts: &BTreeMap<String, String>, found: &mut Vec<Diagnostic>) {
        check_style(path, (&self.font, fonts), (self.color, self.outline), found);
        check_length(format!("{path}.text"), &self.text, found);
        check_size(path, (self.size, self.offset), found);
    }
}

pub(crate) fn check_size(path: &str, (size, offset): (f32, [f32; 2]), found: &mut Vec<Diagnostic>) {
    let is_good = size > 0.0 && size <= MAX_SHARE;
    if !is_good || !offset.iter().all(|it| it.abs() <= MAX_SHARE) {
        let field = if is_good { "offset" } else { "size" };
        found.push(Diagnostic::new(
            "bad_text",
            format!("{path}.{field}"),
            format!("`size` goes above 0 and up to {MAX_SHARE}, `offset` from -{MAX_SHARE} to {MAX_SHARE}"),
            "Use shares of the shorter side of the picture, such as 0.05.",
        ));
    }
}
