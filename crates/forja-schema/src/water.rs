use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;

const MAX_WAVES: f32 = 30.0;
const MAX_FLOW: f32 = 100.0;
const MIN_CLARITY: f32 = 0.01;
const MAX_CLARITY: f32 = 1_000.0;

/// Water that fills the box of an entity up to its top: a puddle, a river, a lake or the sea. Its
/// colour is the one of the entity, seen where it is deep.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Water {
    /// Height of its large waves in metres, from the lowest to the highest: 0.01 in a pond, 0.3 in
    /// a lake with wind, 3 in the open sea.
    #[serde(default = "calm")]
    #[schemars(range(min = 0, max = MAX_WAVES))]
    pub waves: f32,
    /// Where its waves go, along x and z, of any length.
    #[serde(default = "to_the_right")]
    pub direction: [f32; 2],
    /// Metres per second that the water of a river goes, along x and z.
    #[serde(default)]
    #[schemars(inner(range(min = -MAX_FLOW, max = MAX_FLOW)))]
    pub flow: [f32; 2],
    /// Metres of water through which things are still seen.
    #[serde(default = "clear")]
    #[schemars(range(min = MIN_CLARITY, max = MAX_CLARITY))]
    pub clarity: f32,
    /// How much foam there is at the shore and on steep waves, from 0 to 1.
    #[serde(default = "some")]
    #[schemars(range(min = 0, max = 1))]
    pub foam: f32,
}

fn calm() -> f32 {
    0.02
}

fn to_the_right() -> [f32; 2] {
    [1.0, 0.0]
}

fn clear() -> f32 {
    5.0
}

fn some() -> f32 {
    0.5
}

impl Water {
    pub(crate) fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let is_right = |it: f32, least, most| (least..=most).contains(&it);
        let [x, z] = self.direction;
        let has_direction = x.is_finite() && z.is_finite() && (x, z) != (0.0, 0.0);
        let numbers = [
            ("waves", is_right(self.waves, 0.0, MAX_WAVES), "0 to 30 metres"),
            ("direction", has_direction, "two numbers, not both 0"),
            (
                "flow",
                self.flow.iter().all(|it| is_right(*it, -MAX_FLOW, MAX_FLOW)),
                "-100 to 100 metres per second",
            ),
            ("clarity", is_right(self.clarity, MIN_CLARITY, MAX_CLARITY), "0.01 to 1000 metres"),
            ("foam", is_right(self.foam, 0.0, 1.0), "0 to 1"),
        ];
        for (field, is_right, expected) in numbers {
            if !is_right {
                found.push(Diagnostic::new(
                    "bad_water",
                    format!("{path}.{field}"),
                    format!("it must be {expected}"),
                    "The command `schema scene` describes each field of the water.",
                ));
            }
        }
    }
}
