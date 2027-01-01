use std::ops::RangeInclusive;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::material::MAX_FILMS;
use crate::scene::{MAX_COORDINATE, check_color};
use crate::{Coat, Diagnostic};

/// Largest exposure.
const MAX_EXPOSURE: f32 = 100.0;
/// Least and most that the exposure changes by itself, and most seconds that it may take.
const AUTO_EXPOSURES: RangeInclusive<f32> = 0.01..=100.0;
const MAX_ADAPT_SECONDS: f32 = 60.0;
/// Most saturation, and least and most contrast.
const MAX_SATURATION: f32 = 2.0;
const MIN_CONTRAST: f32 = 0.5;
const MAX_CONTRAST: f32 = 2.0;
/// Shortest distance that a fog may let see, and least height it may have, in metres.
const MIN_FOG_METRES: f32 = 0.1;
/// Most entities that matter at once.
const MAX_FOCUSED: usize = 16;

/// Air that hides what is far.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fog {
    /// Metres at which almost nothing is seen: 5 % of a thing and 95 % of the fog.
    #[schemars(range(min = MIN_FOG_METRES, max = MAX_COORDINATE))]
    pub visibility: f32,
    /// Its colour. Without it, the one of the horizon of the `sky`, or `background`, so that far
    /// things disappear in it; or white, when it is `lit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: Option<[f32; 3]>,
    /// Makes it thinner upwards: every so many metres there is a third of it (37 %). At a height of
    /// 0 it is as thick as `visibility` says. Without it the fog is the same everywhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = MIN_FOG_METRES, max = MAX_COORDINATE))]
    pub height: Option<f32>,
    /// The sun, the lamps and the light from all sides light it: it shines around the sun and the
    /// lamps, shadows make rays in it, and it is dark in the night. It also covers the sky and the
    /// background, so in the open it looks best with a `height`. In reflections it has no rays.
    #[serde(default)]
    pub lit: bool,
}

/// An exposure that follows how bright the picture is, as an eye that enters a cave and gets used to
/// the dark. It takes the middle of the picture, without its darkest and its brightest tenth, a part
/// of the way to a middle grey, so that bright places still look brighter than dark ones. It
/// multiplies `exposure`. All of it is optional: `{}` is a good start.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutoExposure {
    /// The least that it multiplies the light by, for bright places: 1 never makes them darker.
    #[serde(default = "quarter")]
    #[schemars(range(min = 0.01, max = 100))]
    pub least: f32,
    /// The most, for dark places: 1 never makes them brighter. A low one keeps the night dark.
    #[serde(default = "four")]
    #[schemars(range(min = 0.01, max = 100))]
    pub most: f32,
    /// Seconds in which it does nine tenths of the change when it gets dark. 0 is at once.
    #[serde(default = "slow")]
    #[schemars(range(min = 0, max = MAX_ADAPT_SECONDS))]
    pub brighten_seconds: f32,
    /// The same when it gets bright, which an eye does sooner.
    #[serde(default = "fast")]
    #[schemars(range(min = 0, max = MAX_ADAPT_SECONDS))]
    pub darken_seconds: f32,
}

/// What the player looks at, such as the two that talk. The sun and the lamps give it the shadows of real
/// light: fine where two things touch, and softer the further they fall. It costs a little in each pixel
/// near it, so it is for close views and talks.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Focus {
    /// Ids of the entities that matter, such as the two that talk. One that is not in the level counts
    /// for nothing.
    #[schemars(length(min = 1, max = MAX_FOCUSED))]
    pub on: Vec<String>,
}

/// Rain. What the open sky reaches gets wet: porous things darken, a film of water shines, and puddles stay
/// where a flat ground is a little lower, as at the foot of a kerb. What has a roof stays dry.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rain {
    /// How wet things are, from 0, dry, to 1, soaked and with puddles. It stays after the rain.
    #[schemars(range(min = 0, max = 1))]
    pub wet: f32,
    /// How much rain falls now, from 0 to 1: its drops leave rings in the water.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub falling: f32,
}

impl Rain {
    fn validate(self, at: &str, found: &mut Vec<Diagnostic>) {
        for (name, value) in [("wet", self.wet), ("falling", self.falling)] {
            if !(0.0..=1.0).contains(&value) {
                found.push(Diagnostic::new(
                    "bad_look",
                    format!("{at}.{name}"),
                    format!("{value} is outside 0 to 1"),
                    "Use 0 for none of it and 1 for the most.",
                ));
            }
        }
    }
}

/// How strong light becomes a colour of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Colors {
    /// As an eye sees them, for a realistic scene. A colour looks the same in the light and in the
    /// shadow, and what is very bright gets white little by little: fire is orange, then yellow, then
    /// white. `contrast` makes no colour stronger.
    Natural,
    /// Stronger in the shadows and with more `contrast`, and pale when very bright.
    Vivid,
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
    /// Changes the exposure little by little with how bright the picture is. Without it the exposure
    /// is always `exposure`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_exposure: Option<AutoExposure>,
    /// The part of the light that spreads around bright things, from 0 to 1. A little, such as 0.05,
    /// is enough.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub glow: f32,
    /// Smooths the steps at the edges of things. Pixel art keeps them in any case.
    #[serde(default = "yes")]
    pub smooth_edges: bool,
    /// Darkens corners and what is under things, where less light arrives. When the sun has `shadows`,
    /// thin things such as blades of grass also cast theirs on what is close. Pixel art goes without it.
    #[serde(default = "yes")]
    pub contact_shade: bool,
    /// Follows the light around the camera, up to about 100 metres away, as things stop it and send it
    /// to each other: the ground lights a wall with its colour, and the sky does not enter a house.
    /// It works in any scene, open or closed, without rooms; where there is one, the room counts. Models
    /// with bones receive this light but do not change it. It needs a capable graphics card.
    #[serde(default)]
    pub bounced_light: bool,
    /// A file next to the scene with the `bounced_light` of the things that do not move, computed before
    /// the game is played: it looks better and takes less of the graphics card. `forja prepare-light`
    /// writes it, and has to run again when those things change. The sun, the sky and the lamps may
    /// change their colour during the game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared_light: Option<String>,
    /// Shiny surfaces of models, such as a polished floor, a puddle or a metal, reflect the whole
    /// scene, also what is hidden or behind the camera. Pixel art goes without it.
    #[serde(default)]
    pub mirrors: bool,
    /// Gives what matters finer and more natural shadows. Pixel art goes without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<Focus>,
    /// Wets what is under the open sky. Use it with `mirrors`. Pixel art goes without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rain: Option<Rain>,
    /// Without it, `vivid` in pixel art, and `natural` in the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<Colors>,
    /// How much the picture gets used to the colour of its lights, as an eye does, from 0 to 1: white
    /// paper looks white in the evening sun and beside a lamp. The engine finds that colour from the
    /// sun, the sky and the lamps near the camera, so write them as they really are. 0 keeps the
    /// colour of the light, as a film does: an evening is orange and a night is blue. Without it, 0.7,
    /// and 0 in pixel art, with `vivid` colours and with a camera without perspective.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub used_to_light: Option<f32>,
    /// Multiplies the red, green and blue of all the light, as a filter in front of the camera:
    /// `[1, 0.85, 0.7]` is warm and `[0.7, 0.85, 1]` is cold.
    #[serde(default = "white")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub tint: [f32; 3],
    /// How strong the colours are: 0 is black and white, 1 leaves them as they are and 2 is the most.
    #[serde(default = "one")]
    #[schemars(range(min = 0, max = MAX_SATURATION))]
    pub saturation: f32,
    /// How far light and dark are from each other: less than 1 brings them closer, more than 1 takes
    /// them apart. A middle grey does not change.
    #[serde(default = "one")]
    #[schemars(range(min = MIN_CONTRAST, max = MAX_CONTRAST))]
    pub contrast: f32,
    /// Materials with `sees_behind` laid over the whole picture, one after another, before the texts, the
    /// particles and the smoke: lines around things, a wave of hot air or the view under water. Their
    /// `color` takes the place of the picture, which is the one that they get.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_FILMS))]
    pub films: Vec<Coat>,
}

impl Default for AutoExposure {
    fn default() -> Self {
        Self { least: quarter(), most: four(), brighten_seconds: slow(), darken_seconds: fast() }
    }
}

impl Default for Look {
    fn default() -> Self {
        Self {
            exposure: one(),
            auto_exposure: None,
            glow: 0.0,
            smooth_edges: yes(),
            contact_shade: yes(),
            bounced_light: false,
            prepared_light: None,
            mirrors: false,
            focus: None,
            rain: None,
            colors: None,
            used_to_light: None,
            tint: white(),
            saturation: one(),
            contrast: one(),
            films: Vec::new(),
        }
    }
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

fn quarter() -> f32 {
    0.25
}

fn four() -> f32 {
    4.0
}

fn slow() -> f32 {
    1.5
}

fn fast() -> f32 {
    0.5
}

fn white() -> [f32; 3] {
    [1.0; 3]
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

impl AutoExposure {
    /// `at` is its place in the scene.
    fn validate(&self, at: &str, found: &mut Vec<Diagnostic>) {
        let seconds = 0.0..=MAX_ADAPT_SECONDS;
        let mut wrong = |name: &str, message: String| {
            found.push(Diagnostic::new(
                "bad_look",
                format!("{at}.{name}"),
                message,
                "Start with `\"auto_exposure\": {}`, which has good values for all of it.",
            ));
        };
        for (name, value, range) in [
            ("least", self.least, AUTO_EXPOSURES),
            ("most", self.most, AUTO_EXPOSURES),
            ("brighten_seconds", self.brighten_seconds, seconds.clone()),
            ("darken_seconds", self.darken_seconds, seconds),
        ] {
            if !range.contains(&value) {
                wrong(name, format!("{value} is outside {} to {}", range.start(), range.end()));
            }
        }
        if self.least > self.most {
            wrong("least", format!("{} is more than `most`, {}", self.least, self.most));
        }
    }
}

impl Focus {
    /// `at` is its place in the scene.
    fn validate(&self, at: &str, found: &mut Vec<Diagnostic>) {
        if !(1..=MAX_FOCUSED).contains(&self.on.len()) {
            found.push(Diagnostic::new(
                "bad_look",
                format!("{at}.on"),
                format!("{} ids, and it needs 1 to {MAX_FOCUSED}", self.on.len()),
                "Write the ids of what the player looks at, such as `[\"hero\"]`.",
            ));
        }
    }
}

impl Look {
    /// Names of what it turns on that takes a while to prepare the first time.
    pub fn slow_to_start(&self) -> impl Iterator<Item = &'static str> + use<> {
        let effects = [
            ("auto_exposure", self.auto_exposure.is_some()),
            ("contact_shade", self.contact_shade),
            ("bounced_light", self.bounced_light),
            ("mirrors", self.mirrors),
            ("focus", self.focus.is_some()),
            ("rain", self.rain.is_some()),
        ];
        effects.into_iter().filter(|(_, is_on)| *is_on).map(|(name, _)| name)
    }

    /// `at` is its place in the scene.
    pub(crate) fn validate(&self, at: &str, found: &mut Vec<Diagnostic>) {
        check_color(&format!("{at}.tint"), self.tint, found);
        if let Some(file) = &self.prepared_light
            && !(self.bounced_light && file.ends_with(".light"))
        {
            found.push(Diagnostic::new(
                "bad_look",
                format!("{at}.prepared_light"),
                "it needs `bounced_light`, and the name of a file that ends in `.light`",
                "Write `\"bounced_light\": true` beside it, and a name such as `level.light`.",
            ));
        }
        if let Some(auto) = &self.auto_exposure {
            auto.validate(&format!("{at}.auto_exposure"), found);
        }
        if let Some(focus) = &self.focus {
            focus.validate(&format!("{at}.focus"), found);
        }
        if let Some(rain) = self.rain {
            rain.validate(&format!("{at}.rain"), found);
        }
        for (name, value, range) in [
            ("exposure", self.exposure, 0.0..=MAX_EXPOSURE),
            ("glow", self.glow, 0.0..=1.0),
            ("used_to_light", self.used_to_light.unwrap_or(0.0), 0.0..=1.0),
            ("saturation", self.saturation, 0.0..=MAX_SATURATION),
            ("contrast", self.contrast, MIN_CONTRAST..=MAX_CONTRAST),
        ] {
            if !range.contains(&value) {
                found.push(Diagnostic::new(
                    "bad_look",
                    format!("{at}.{name}"),
                    format!("{value} is outside {} to {}", range.start(), range.end()),
                    "Start with a `glow` of 0.05, and with 1 for the rest.",
                ));
            }
        }
    }
}
