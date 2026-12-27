use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;

/// What an entity looks like; `size` is always the box around it before it turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// A box.
    #[default]
    Box,
    /// A ball: the three sides of `size` are its diameter.
    Ball,
    /// A standing cylinder with round ends: `size` is its diameter, its whole height and its
    /// diameter again.
    Capsule,
}

impl Shape {
    pub(crate) fn check_size(self, path: &str, size: [f32; 3], found: &mut Vec<Diagnostic>) {
        let [width, height, depth] = size;
        let (fits, need) = match self {
            Self::Box => (true, ""),
            Self::Ball => (width == height && width == depth, "three equal sides"),
            Self::Capsule => (
                width == depth && height >= width,
                "equal width and depth, and at least as much height",
            ),
        };
        if !fits {
            found.push(Diagnostic::new(
                "size_does_not_fit_shape",
                format!("{path}.size"),
                format!("this shape needs {need}"),
                "Change `size`, or remove `shape` to get a box.",
            ));
        }
    }
}
