use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::scene::check_coordinates;

/// Brightest light of each colour.
pub(crate) const MAX_LIGHT: f32 = 100.0;

/// The light that comes from far away, the same everywhere, and the one that comes from all sides.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sun {
    /// The direction towards the sun, of any length: `[0, 1, 0]` is straight above.
    pub direction: [f32; 3],
    /// Light on a surface that looks at the sun. Above 1 it needs `look` not to be cut.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub color: [f32; 3],
    /// Light on every surface, also in the shadow.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub ambient: [f32; 3],
    /// Whether things cast shadows. A see-through surface never does.
    #[serde(default = "yes")]
    pub shadows: bool,
}

fn yes() -> bool {
    true
}

/// The light of a scene without `sun`: white, from above the right of the camera, without shadows.
impl Default for Sun {
    fn default() -> Self {
        Self { direction: [0.36, 0.80, 0.48], color: [0.65; 3], ambient: [0.35; 3], shadows: false }
    }
}

impl Sun {
    pub(crate) fn validate(&self, found: &mut Vec<Diagnostic>) {
        check_coordinates("sun.direction", &self.direction, found);
        for (name, light) in [("color", self.color), ("ambient", self.ambient)] {
            if !light.iter().all(|channel| (0.0..=MAX_LIGHT).contains(channel)) {
                found.push(Diagnostic::new(
                    "bad_light",
                    format!("sun.{name}"),
                    format!("each channel must be between 0 and {MAX_LIGHT}"),
                    "Use linear red, green and blue, such as [0.8, 0.75, 0.65].",
                ));
            }
        }
        if self.direction.iter().all(|it| it.abs() < 1e-3) {
            found.push(Diagnostic::new(
                "bad_sun_direction",
                "sun.direction",
                "it says no direction",
                "Give the direction towards the sun, such as [0.4, 0.8, 0.5].",
            ));
        }
    }
}
