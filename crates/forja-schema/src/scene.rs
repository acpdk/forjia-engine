use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;

/// Most entities a scene may hold.
pub const MAX_ENTITIES: usize = 10_000;
/// Longest entity id, in bytes.
pub const MAX_ID_LENGTH: usize = 64;

/// The start of a level. Metres, Y up, right-handed; colours are linear RGB from 0 to 1.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// Start of the random sequence; the same seed and inputs give the same game.
    pub seed: u64,
    /// Colour behind everything.
    pub background: [f32; 3],
    /// Point of view.
    pub camera: Camera,
    /// Everything in the level; each `id` is unique.
    pub entities: Vec<Entity>,
}

/// Point of view of a scene.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    /// Where the camera is.
    pub position: [f32; 3],
    /// The point it looks at; not straight above or below `position`.
    pub target: [f32; 3],
    /// How depth is drawn.
    pub projection: Projection,
}

/// How depth is drawn.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Projection {
    /// Far things look smaller.
    Perspective {
        /// Vertical angle of view, between 1 and 170 degrees.
        fov_degrees: f32,
    },
    /// Size does not change with distance; for 2D and isometric games.
    Orthographic {
        /// Height of the visible area, in metres.
        height: f32,
    },
}

/// One thing in the level, drawn as a box.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    /// Unique name: lowercase letters, digits, `_` and `-`.
    pub id: String,
    /// Roles the game rules look for, such as `player`.
    #[serde(default)]
    pub tags: BTreeSet<String>,
    /// Centre of the box.
    pub position: [f32; 3],
    /// Full width, height and depth; each above 0.
    pub size: [f32; 3],
    /// Colour of the box.
    pub color: [f32; 3],
}

impl Scene {
    /// Every rule the types cannot express that this scene breaks.
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, &mut found);
        check_color("background", self.background, &mut found);
        self.camera.validate(&mut found);
        if self.entities.len() > MAX_ENTITIES {
            found.push(Diagnostic::new(
                "too_many_entities",
                "entities",
                format!("{} entities, the limit is {MAX_ENTITIES}", self.entities.len()),
                "Remove entities or split the level into several scenes.",
            ));
            return found;
        }
        let mut ids = BTreeSet::new();
        for (index, entity) in self.entities.iter().enumerate() {
            entity.validate(&format!("entities[{index}]"), &mut found);
            if !ids.insert(&entity.id) {
                found.push(Diagnostic::new(
                    "duplicate_id",
                    format!("entities[{index}].id"),
                    format!("`{}` is already used by another entity", entity.id),
                    "Give each entity its own id.",
                ));
            }
        }
        found
    }
}

impl Camera {
    fn validate(&self, found: &mut Vec<Diagnostic>) {
        check_finite("camera.position", &self.position, found);
        check_finite("camera.target", &self.target, found);
        let [from_x, _, from_z] = self.position;
        let [to_x, _, to_z] = self.target;
        if from_x == to_x && from_z == to_z {
            found.push(Diagnostic::new(
                "vertical_camera",
                "camera.target",
                "the camera looks straight up or down, or at itself, so `up` is undefined",
                "Move `target` or `position` a little in x or z, for example by 0.01.",
            ));
        }
        match self.projection {
            Projection::Perspective { fov_degrees } if !(1.0..=170.0).contains(&fov_degrees) => {
                found.push(Diagnostic::new(
                    "bad_fov",
                    "camera.projection.fov_degrees",
                    format!("{fov_degrees} is outside 1 to 170"),
                    "Use a value from 1 to 170, such as 60.",
                ));
            }
            Projection::Orthographic { height } if !(height.is_finite() && height > 0.0) => {
                found.push(Diagnostic::new(
                    "bad_height",
                    "camera.projection.height",
                    format!("{height} is not a height above 0"),
                    "Use the visible height in metres, such as 10.",
                ));
            }
            _ => {}
        }
    }
}

impl Entity {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c);
        if self.id.is_empty() || self.id.len() > MAX_ID_LENGTH || !self.id.chars().all(allowed) {
            found.push(Diagnostic::new(
                "bad_id",
                format!("{path}.id"),
                format!("an id has 1 to {MAX_ID_LENGTH} characters: a-z, 0-9, `_` and `-`"),
                "Rename it, for example `coin_1`.",
            ));
        }
        check_finite(&format!("{path}.position"), &self.position, found);
        check_color(&format!("{path}.color"), self.color, found);
        if !self.size.iter().all(|side| side.is_finite() && *side > 0.0) {
            found.push(Diagnostic::new(
                "bad_size",
                format!("{path}.size"),
                "every side must be a number above 0",
                "Use metres, such as [1, 1, 1].",
            ));
        }
    }
}

pub(crate) fn check_format(format: u32, found: &mut Vec<Diagnostic>) {
    if format != crate::FORMAT_VERSION {
        found.push(Diagnostic::new(
            "unknown_format",
            "format",
            format!("format {format} is not supported"),
            format!("Write {}.", crate::FORMAT_VERSION),
        ));
    }
}

fn check_finite(path: &str, values: &[f32; 3], found: &mut Vec<Diagnostic>) {
    if !values.iter().all(|value| value.is_finite()) {
        found.push(Diagnostic::new(
            "not_finite",
            path,
            "a number is too large for a 32-bit float",
            "Use a smaller number.",
        ));
    }
}

fn check_color(path: &str, color: [f32; 3], found: &mut Vec<Diagnostic>) {
    if !color.iter().all(|channel| (0.0..=1.0).contains(channel)) {
        found.push(Diagnostic::new(
            "bad_color",
            path,
            "each channel must be between 0 and 1",
            "Divide 0-255 values by 255.",
        ));
    }
}
