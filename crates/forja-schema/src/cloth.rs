use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::shape::only_a_name;

/// Shortest and longest side of a cloth, in metres.
const MIN_SIDE: f32 = 0.05;
const MAX_SIDE: f32 = 50.0;
/// Most cloth for each metre that it takes.
const MAX_FULLNESS: f32 = 4.0;

/// A sheet of cloth instead of the shape, such as a flag, a curtain or a cape. It fills the width
/// and height of the `size` of its entity and looks at +z before it turns. It hangs from what holds
/// it, moves with the wind of the scene and rests on what has `physics`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cloth {
    /// The part that stays in its place in the entity; the rest hangs.
    #[serde(default, deserialize_with = "only_a_name")]
    pub held: Held,
    /// Metres of cloth for each metre of width, gathered in folds: 1 is flat, as a flag, and 2 a
    /// curtain. More than 1 only when it is held at the top.
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = MAX_FULLNESS))]
    pub fullness: f32,
    /// How hard it is to bend: 0 is silk, 0.3 cotton and 1 thick canvas.
    #[serde(default = "a_little")]
    #[schemars(range(min = 0, max = 1))]
    pub stiffness: f32,
    /// How much it shines: 0 is wool and 1 satin.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub shine: f32,
    /// How bright its folds are at their edges, where short hairs take the light: 1 is velvet.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub fuzz: f32,
    /// The share of the light behind it that goes through: 0 is leather and 0.6 a thin curtain.
    #[serde(default = "a_little")]
    #[schemars(range(min = 0, max = 1))]
    pub thinness: f32,
}

/// What holds a cloth, seen from the front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Held {
    /// The whole upper side, as a curtain or a cape.
    #[default]
    Top,
    /// The two upper corners, as a sheet on a line.
    TopCorners,
    /// The whole left side, as a flag.
    Left,
    /// The four corners, as an awning.
    Corners,
    /// Nothing: it falls.
    Nothing,
}

fn one() -> f32 {
    1.0
}

fn a_little() -> f32 {
    0.3
}

impl Default for Cloth {
    fn default() -> Self {
        Self {
            held: Held::default(),
            fullness: one(),
            stiffness: a_little(),
            shine: 0.0,
            fuzz: 0.0,
            thinness: a_little(),
        }
    }
}

impl Cloth {
    pub(crate) fn validate(&self, path: &str, size: [f32; 3], found: &mut Vec<Diagnostic>) {
        let share = 0.0..=1.0;
        for (field, value, range) in [
            ("fullness", self.fullness, 1.0..=MAX_FULLNESS),
            ("stiffness", self.stiffness, share.clone()),
            ("shine", self.shine, share.clone()),
            ("fuzz", self.fuzz, share.clone()),
            ("thinness", self.thinness, share),
        ] {
            if !range.contains(&value) {
                found.push(Diagnostic::new(
                    "bad_cloth",
                    format!("{path}.cloth.{field}"),
                    format!("{value} is outside {} to {}", range.start(), range.end()),
                    "The command `schema scene` describes each field of a cloth.",
                ));
            }
        }
        if self.fullness > 1.0 && !matches!(self.held, Held::Top | Held::TopCorners) {
            found.push(Diagnostic::new(
                "bad_cloth",
                format!("{path}.cloth.fullness"),
                "only a cloth held at the top gathers in folds",
                "Leave `fullness` out, or hold it at the `top`.",
            ));
        }
        let [width, height, _] = size;
        if ![width, height].iter().all(|side| (MIN_SIDE..=MAX_SIDE).contains(side)) {
            found.push(Diagnostic::new(
                "bad_cloth",
                format!("{path}.size"),
                format!("a cloth measures {MIN_SIDE} to {MAX_SIDE} metres in width and height"),
                "The first two numbers of `size` are its width and its height.",
            ));
        }
    }
}
