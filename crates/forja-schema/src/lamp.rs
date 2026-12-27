use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::sky::check_light;
use crate::sun::MAX_LIGHT;

/// Shortest and longest reach of a lamp, in metres.
const MIN_REACH: f32 = 0.1;
const MAX_REACH: f32 = 1_000.0;

/// Light that an entity gives to all sides from its centre: a torch, a street lamp, a spell.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lamp {
    /// Light on a surface one metre away. At two metres there is a quarter of it.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub color: [f32; 3],
    /// Metres at which nothing of it is left. The shorter it is, the faster the game runs.
    #[schemars(range(min = MIN_REACH, max = MAX_REACH))]
    pub reach: f32,
    /// Whether things stop its light. What is inside the box of the entity does not.
    #[serde(default)]
    pub shadows: bool,
}

impl Lamp {
    pub(crate) fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        check_light(&format!("{path}.color"), self.color, found);
        if !(MIN_REACH..=MAX_REACH).contains(&self.reach) {
            found.push(Diagnostic::new(
                "bad_reach",
                format!("{path}.reach"),
                format!("{} is outside {MIN_REACH} to {MAX_REACH}", self.reach),
                "Use metres, such as 8.",
            ));
        }
    }
}
