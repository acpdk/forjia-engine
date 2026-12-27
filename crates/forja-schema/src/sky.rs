use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::sun::MAX_LIGHT;

/// What surrounds the level, instead of one colour: things receive its light from each side, and
/// metal and shiny surfaces reflect it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sky {
    /// Light from straight above.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub top: [f32; 3],
    /// Light from the horizon.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub horizon: [f32; 3],
    /// Light from below: what the ground around the level sends back.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub ground: [f32; 3],
}

impl Sky {
    pub(crate) fn validate(&self, found: &mut Vec<Diagnostic>) {
        for (name, light) in [("top", self.top), ("horizon", self.horizon), ("ground", self.ground)]
        {
            check_light(&format!("sky.{name}"), light, found);
        }
    }
}

pub(crate) fn check_light(path: &str, light: [f32; 3], found: &mut Vec<Diagnostic>) {
    if !light.iter().all(|channel| (0.0..=MAX_LIGHT).contains(channel)) {
        found.push(Diagnostic::new(
            "bad_light",
            path,
            format!("each channel must be between 0 and {MAX_LIGHT}"),
            "Use linear red, green and blue, such as [0.8, 0.75, 0.65].",
        ));
    }
}
