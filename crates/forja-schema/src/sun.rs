use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::check_coordinates;
use crate::sky::check_light;
use crate::{Diagnostic, FAR_METRES, NEAR_METRES};

/// Brightest light of each colour.
pub(crate) const MAX_LIGHT: f32 = 100.0;

/// The light that comes from far away, the same everywhere, and the one that comes from all sides.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sun {
    /// The direction towards the sun, of any length: `[0, 1, 0]` is straight above.
    pub direction: [f32; 3],
    /// Light on a surface that looks at the sun. Above 1 it needs `look` not to be cut. The real one
    /// is `[1, 0.89, 0.75]` when high, `[1, 0.73, 0.5]` low in the sky and `[1, 0.58, 0.26]` at its
    /// end, times how strong it is: 5 to 10 times the light of the sky. The sky is
    /// `[0.41, 0.54, 1]` when clear and `[0.77, 0.8, 1]` with clouds.
    /// The light of a full moon with its sky is almost white, `[0.94, 0.91, 1]`, and only weaker.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub color: [f32; 3],
    /// Light on every surface, also in the shadow.
    ///
    /// With a `sky` its light takes the place of this one.
    #[schemars(inner(range(min = 0, max = MAX_LIGHT)))]
    pub ambient: [f32; 3],
    /// Whether things cast shadows. A see-through surface never does.
    #[serde(default = "yes")]
    pub shadows: bool,
    /// Metres from the camera at which the first three of the four maps of its shadows end, each further
    /// than the one before. Without it they follow how far the furthest thing is.
    ///
    /// The command `rehearse` finds it from plays of the level. A camera without perspective, and a picture
    /// whose furthest thing is nearer than the last of them, do not use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = NEAR_METRES, max = FAR_METRES)))]
    pub shadow_ends: Option<[f32; 3]>,
}

fn yes() -> bool {
    true
}

/// The light of a scene without `sun`: white, from above the right of the camera, without shadows.
impl Default for Sun {
    fn default() -> Self {
        Self {
            direction: [0.36, 0.80, 0.48],
            color: [0.65; 3],
            ambient: [0.35; 3],
            shadows: false,
            shadow_ends: None,
        }
    }
}

impl Sun {
    pub(crate) fn validate(&self, found: &mut Vec<Diagnostic>) {
        check_coordinates("sun.direction", &self.direction, found);
        for (name, light) in [("color", self.color), ("ambient", self.ambient)] {
            check_light(&format!("sun.{name}"), light, found);
        }
        if let Some(ends) = self.shadow_ends {
            let [first, second, third] = ends;
            let is_inside = ends.iter().all(|it| (NEAR_METRES..=FAR_METRES).contains(it));
            if !(is_inside && first < second && second < third) {
                found.push(Diagnostic::new(
                    "bad_shadow_ends",
                    "sun.shadow_ends",
                    format!(
                        "they are not three growing distances from {NEAR_METRES} to {FAR_METRES}"
                    ),
                    "Take it out, or write the ones that `rehearse` finds.",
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
