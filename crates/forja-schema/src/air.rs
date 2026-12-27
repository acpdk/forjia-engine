use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::scene::{MAX_COORDINATE, check_color};

/// Largest exposure.
const MAX_EXPOSURE: f32 = 100.0;
/// Shortest distance that a fog may let see, and least height it may have, in metres.
const MIN_FOG_METRES: f32 = 0.1;

/// Air that hides what is far.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fog {
    /// Metres at which almost nothing is seen: 5 % of a thing and 95 % of the fog.
    #[schemars(range(min = MIN_FOG_METRES, max = MAX_COORDINATE))]
    pub visibility: f32,
    /// Its colour. Without it, the one of the horizon of the `sky`, or `background`, so that far things disappear in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: Option<[f32; 3]>,
    /// Makes it thinner upwards: every so many metres there is a third of it (37 %). At a height of
    /// 0 it is as thick as `visibility` says. Without it the fog is the same everywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = MIN_FOG_METRES, max = MAX_COORDINATE))]
    pub height: Option<f32>,
}

/// How the light of the scene becomes a picture, as in a camera. With it, light brighter than white
/// keeps its shape and colour instead of turning into a flat stain.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// Multiplies all the light: 2 makes the picture twice as bright.
    #[serde(default = "one")]
    #[schemars(range(min = 0, max = MAX_EXPOSURE))]
    pub exposure: f32,
    /// The part of the light that spreads around bright things, from 0 to 1. A little, such as 0.05,
    /// is enough.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub glow: f32,
    /// Smooths the steps at the edges of things. Pixel art keeps them in any case.
    #[serde(default = "yes")]
    pub smooth_edges: bool,
    /// Darkens corners and what is under things, where less light arrives. Pixel art goes without it.
    #[serde(default = "yes")]
    pub contact_shade: bool,
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

impl Fog {
    pub(crate) fn validate(&self, found: &mut Vec<Diagnostic>) {
        check_color("fog.color", self.color.unwrap_or_default(), found);
        for (name, metres) in [("visibility", Some(self.visibility)), ("height", self.height)] {
            if metres.is_some_and(|it| !(MIN_FOG_METRES..=MAX_COORDINATE).contains(&it)) {
                found.push(Diagnostic::new(
                    "bad_fog",
                    format!("fog.{name}"),
                    format!("it must be between {MIN_FOG_METRES} and {MAX_COORDINATE}"),
                    "Use metres, such as 80.",
                ));
            }
        }
    }
}

impl Look {
    pub(crate) fn validate(&self, found: &mut Vec<Diagnostic>) {
        for (name, value, most) in
            [("exposure", self.exposure, MAX_EXPOSURE), ("glow", self.glow, 1.0)]
        {
            if !(0.0..=most).contains(&value) {
                found.push(Diagnostic::new(
                    "bad_look",
                    format!("look.{name}"),
                    format!("{value} is outside 0 to {most}"),
                    "Start with an `exposure` of 1 and a `glow` of 0.05.",
                ));
            }
        }
    }
}
