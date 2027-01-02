use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::sky::check_light;
use crate::sun::MAX_LIGHT;

/// Shortest and longest reach of a lamp, in metres.
const MIN_REACH: f32 = 0.1;
const MAX_REACH: f32 = 1_000.0;
/// Widest lamp for the shadows of a flat level, in metres.
const MAX_SOFTNESS: f32 = 10.0;

/// Light that an entity gives to all sides from its centre: a torch, a street lamp, a spell. It is as large as
/// the box of the entity, which makes its highlight on shiny things as wide.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lamp {
    /// Light on a surface one metre away. At two metres there is a quarter of it. That of a candle or
    /// a fire is really `[1, 0.24, 0]` times how strong it is, and that of a warm bulb `[1, 0.42, 0.1]`.
    /// Write the real one: the picture gets used to it as `look.used_to_light` says.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub color: [f32; 3],
    /// Metres at which nothing of it is left. The shorter it is, the faster the game runs.
    #[schemars(range(min = MIN_REACH, max = MAX_REACH))]
    pub reach: f32,
    /// Whether things stop its light. What is inside the box of the entity does not.
    #[serde(default)]
    pub shadows: bool,
    /// Whether the entities with `blocks_light` stop its light, for a level seen from one side or
    /// from above along z: their shadow goes away from the lamp across x and y, whatever the z of
    /// each thing. It needs no `shadows`, which is for the depth of a 3D level and costs more. The
    /// shadow is seen on what receives light: shapes, models, and sheets with `relief` or `lit`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flat_shadows: bool,
    /// Width in metres of what gives the light, for `flat_shadows`. 0 gives sharp edges, as pixel art
    /// wants; with 0.3 the edge of a shadow gets softer the farther it is from what casts it.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = 0, max = MAX_SOFTNESS))]
    pub softness: f32,
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for a reference")]
fn is_zero(number: &f32) -> bool {
    *number == 0.0
}

/// White light without shadows.
impl Default for Lamp {
    fn default() -> Self {
        Self { color: [1.0; 3], reach: 8.0, shadows: false, flat_shadows: false, softness: 0.0 }
    }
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
        if !(0.0..=MAX_SOFTNESS).contains(&self.softness) {
            found.push(Diagnostic::new(
                "bad_softness",
                format!("{path}.softness"),
                format!("{} is outside 0 to {MAX_SOFTNESS}", self.softness),
                "Use metres: 0 for sharp edges, or such as 0.3 for soft ones.",
            ));
        } else if self.softness > 0.0 && !self.flat_shadows {
            found.push(Diagnostic::new(
                "bad_softness",
                format!("{path}.softness"),
                "it only changes `flat_shadows`, which this lamp does not have",
                "Add `\"flat_shadows\": true` beside it, or leave `softness` out.",
            ));
        }
    }
}
