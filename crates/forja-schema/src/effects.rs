use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{MAX_ENTITIES, check_coordinates, check_name};
use crate::sprites::{check_animation, check_sheet};
use crate::sun::MAX_LIGHT;
use crate::{Diagnostic, Scene};

/// Most effects of one scene.
pub(crate) const MAX_EFFECTS: usize = 256;
/// Most particles of one effect.
pub const MAX_PARTICLES: u32 = 10_000;
/// Shortest and longest life of a particle, in seconds.
const LIFE: std::ops::RangeInclusive<f32> = 0.01..=60.0;
/// Largest speed, in metres per second, acceleration and size of a particle.
const MAX_MOTION: f32 = 1_000.0;
const MAX_STRETCH: f32 = 100.0;
const MAX_DRAG: f32 = 100.0;
const MAX_SPIN: f32 = 10_000.0;
/// Most effects that one shows with it.
const MAX_WITH: usize = 8;

/// Many small lights or puffs that are born, move and disappear: fire, smoke, sparks, rain.
/// They only change the picture, and the same tick always shows the same ones.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    /// Particles alive at the same time. Each is born in a different place of the box of its
    /// entity.
    #[schemars(range(min = 1, max = MAX_PARTICLES))]
    pub count: u32,
    /// Seconds that each one lasts.
    #[schemars(range(min = LIFE_MIN, max = LIFE_MAX))]
    pub life: f32,
    /// Whether all of them are born together and the effect ends with them, as in an explosion.
    /// Otherwise they are born one after another without end.
    #[serde(default)]
    pub once: bool,
    /// Where they go, of any length. It turns with the entity.
    #[serde(default = "up")]
    pub direction: [f32; 3],
    /// Degrees that they may go away from `direction`; 180 is to everywhere.
    #[serde(default)]
    #[schemars(range(min = 0, max = 180))]
    pub spread: f32,
    /// Slowest and fastest start, in metres per second.
    #[serde(default)]
    #[schemars(inner(range(min = 0, max = MAX_MOTION)))]
    pub speed: [f32; 2],
    /// How their speed changes, in metres per second each second: `[0, -9.8, 0]` makes them fall.
    #[serde(default)]
    #[schemars(inner(range(min = -MAX_MOTION, max = MAX_MOTION)))]
    pub gravity: [f32; 3],
    /// How much the air slows them, as the share of their speed that they lose each second at
    /// first. With `gravity` they end at a steady speed: `gravity` divided by `drag`.
    #[serde(default)]
    #[schemars(range(min = 0, max = MAX_DRAG))]
    pub drag: f32,
    /// Metres that the turns of the air take them away from their way when they grow old. Smoke
    /// curls with it.
    #[serde(default)]
    #[schemars(range(min = 0, max = MAX_MOTION))]
    pub swirl: f32,
    /// Whether they stay behind when the entity moves, as the smoke of a chimney of a train.
    /// Otherwise they go with it.
    #[serde(default)]
    pub trail: bool,
    /// Width when they are born and when they disappear, in metres.
    #[schemars(inner(range(min = 0, max = MAX_MOTION)))]
    pub size: [f32; 2],
    /// Colour when they are born and when they disappear. Above 1 it glows,
    /// if the scene has a `look`. The colour of the entity multiplies it.
    #[schemars(inner(inner(range(min = 0, max = MAX_LIGHT))))]
    pub color: [[f32; 3]; 2],
    /// How much they hide when they are born and when they disappear, from 0 to 1.
    #[serde(default = "fade")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub opacity: [f32; 2],
    /// Whether they add their light to what is behind, as sparks, instead of hiding it, as smoke.
    #[serde(default)]
    pub adds_light: bool,
    /// A picture on each one, instead of a round puff: flames, leaves or drops. `color` multiplies
    /// it and `ragged` eats it too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<EffectImage>,
    /// How much of their edge a moving noise eats, from 0, round, to 1. It gives flames their
    /// tongues and smoke its curls.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub ragged: f32,
    /// How many times longer than wide they are, along the way they go: flames, rain or sparks.
    #[serde(default = "round")]
    #[schemars(range(min = 1, max = MAX_STRETCH))]
    pub stretch: f32,
    /// Slowest and fastest turn, in degrees per second, for leaves or debris. Half of them turn to
    /// each side, from any angle. Without it, or with `stretch`, they do not turn.
    #[serde(default)]
    #[schemars(inner(range(min = 0, max = MAX_SPIN)))]
    pub spin: [f32; 2],
    /// Whether the light of the scene falls on them, as on smoke or dust. Otherwise they are seen in
    /// the dark, as flames.
    #[serde(default)]
    pub lit: bool,
    /// What each particle looks like.
    #[serde(default, skip_serializing_if = "is_puffs")]
    pub made_of: Matter,
    /// How much of the `wind` of the scene moves them, from 0 to 1. The larger `drag` is, the sooner
    /// they go with it; without `drag` it does nothing, except to flames, which lean.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = 0, max = 1))]
    pub wind: f32,
    /// Other effects of `effects` that are shown with this one, in the same box: the smoke and the embers
    /// of a fire, or the sparks of an explosion. Those have no `with` of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_WITH))]
    pub with: Vec<String>,
    /// Metres over the box where they are born, as smoke over flames. The `wind` takes the place aside.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = 0, max = MAX_MOTION))]
    pub above: f32,
    /// The share of the box where they are born, in its middle, from 0 to 1.
    #[serde(default = "round", skip_serializing_if = "is_one")]
    #[schemars(range(min = 0, max = 1))]
    pub within: f32,
    /// Seconds that they wait after the emitter starts.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = 0, max = LIFE_MAX))]
    pub wait: f32,
    /// Whether the numbers are those of a box a metre wide, and all grow with the box: the same fire is
    /// then a candle or a house that burns. What is 4 times larger takes twice as long, as real fire,
    /// smoke and water do.
    #[serde(default, skip_serializing_if = "is_false")]
    pub grows: bool,
    /// Whether it was already there before the game, if it starts at tick 0: the first picture shows a fire
    /// that burns and not one that starts. It is not for `once`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub begun: bool,
}

/// What each particle of an effect looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Matter {
    /// A round puff: smoke, dust, sparks or drops.
    #[default]
    Puffs,
    /// A whole flame, which stands on the place where it is born, goes towards `direction` and burns
    /// as long as it lives. It is twice as high as `size`, times `stretch`. `color` is where it is
    /// hottest and where it is coldest. A few are enough: 7 for a campfire. `ragged` gives it
    /// small tongues and veins, as real fire has; with 0 it is smooth, as in a drawing. `spin` and `lit` do
    /// nothing.
    Flames,
    /// A puff that burns when it is born and ends as smoke, for explosions. `color` is that of its fire
    /// and that of its smoke. It needs `ragged`; `lit` puts light only on its smoke.
    Blast,
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for a reference")]
fn is_puffs(matter: &Matter) -> bool {
    *matter == Matter::Puffs
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for a reference")]
fn is_zero(number: &f32) -> bool {
    *number == 0.0
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for a reference")]
fn is_one(number: &f32) -> bool {
    *number == 1.0
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for a reference")]
fn is_false(value: &bool) -> bool {
    !*value
}

const LIFE_MIN: f32 = *LIFE.start();
const LIFE_MAX: f32 = *LIFE.end();

/// The picture of each particle.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectImage {
    /// Name of the sheet, from `sheets`. What is half transparent in it is so here too.
    pub sheet: String,
    /// Name of the animation, from the sheet. It lasts as long as the particle, whatever its
    /// `ticks` say, and each cell melts into the next.
    pub animation: String,
}

/// What an entity shows of the effects of the scene.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Emitter {
    /// Name of the effect, from `effects`.
    pub effect: String,
    /// The tick when it starts. Until then there is nothing.
    #[serde(default)]
    pub start: u64,
}

fn up() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}

fn round() -> f32 {
    1.0
}

fn fade() -> [f32; 2] {
    [1.0, 0.0]
}

impl Effect {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        check_coordinates(&format!("{path}.direction"), &self.direction, found);
        let moves = self.speed != [0.0; 2];
        let numbers = [
            ("count", (1..=MAX_PARTICLES).contains(&self.count), "a whole number from 1 to 10000"),
            ("life", LIFE.contains(&self.life), "0.01 to 60 seconds"),
            ("direction", !moves || self.direction != [0.0; 3], "not all 0"),
            ("spread", (0.0..=180.0).contains(&self.spread), "0 to 180 degrees"),
            ("speed", are_within(&self.speed, 0.0, MAX_MOTION), "0 to 1000 metres per second"),
            ("speed", self.speed[0] <= self.speed[1], "the slowest and then the fastest"),
            ("gravity", are_within(&self.gravity, -MAX_MOTION, MAX_MOTION), "-1000 to 1000"),
            ("drag", (0.0..=MAX_DRAG).contains(&self.drag), "0 to 100"),
            ("swirl", (0.0..=MAX_MOTION).contains(&self.swirl), "0 to 1000 metres"),
            ("size", are_within(&self.size, 0.0, MAX_MOTION), "0 to 1000 metres"),
            ("color", are_within(self.color.as_flattened(), 0.0, MAX_LIGHT), "0 to 100"),
            ("ragged", (0.0..=1.0).contains(&self.ragged), "0 to 1"),
            ("stretch", (1.0..=MAX_STRETCH).contains(&self.stretch), "1 to 100"),
            ("spin", are_within(&self.spin, 0.0, MAX_SPIN), "0 to 10000 degrees per second"),
            ("spin", self.spin[0] <= self.spin[1], "the slowest and then the fastest"),
            ("opacity", are_within(&self.opacity, 0.0, 1.0), "0 to 1"),
            ("wind", (0.0..=1.0).contains(&self.wind), "0 to 1"),
            ("with", self.with.len() <= MAX_WITH, "at most 8 names"),
            ("above", (0.0..=MAX_MOTION).contains(&self.above), "0 to 1000 metres"),
            ("within", (0.0..=1.0).contains(&self.within), "0 to 1"),
            ("wait", (0.0..=LIFE_MAX).contains(&self.wait), "0 to 60 seconds"),
            ("begun", !self.begun || !self.once, "left out with `once`"),
            (
                "image",
                self.made_of == Matter::Puffs || self.image.is_none(),
                "left out: only puffs show a picture",
            ),
        ];
        for (field, is_right, expected) in numbers {
            if !is_right {
                found.push(Diagnostic::new(
                    "bad_effect",
                    format!("{path}.{field}"),
                    format!("it must be {expected}"),
                    "The command `schema scene` describes each field of an effect.",
                ));
            }
        }
    }
}

fn are_within(values: &[f32], least: f32, most: f32) -> bool {
    values.iter().all(|value| (least..=most).contains(value))
}

impl Scene {
    /// Checks the effects and what names them.
    pub(crate) fn check_effects(&self, found: &mut Vec<Diagnostic>) {
        if self.effects.len() > MAX_EFFECTS {
            found.push(Diagnostic::new(
                "too_many_effects",
                "effects",
                format!("{} effects, the limit is {MAX_EFFECTS}", self.effects.len()),
                "Keep only the ones this level uses.",
            ));
            return;
        }
        for (name, effect) in &self.effects {
            check_name("effects", name, found);
            effect.validate(&format!("effects.{name}"), found);
            if let Some(image) = &effect.image {
                let path = format!("effects.{name}.image");
                check_sheet(&path, &self.sheets, &image.sheet, found);
                let path = format!("{path}.animation");
                check_animation(&path, &self.sheets, &image.sheet, &image.animation, found);
            }
        }
        for (name, effect) in &self.effects {
            for (index, other) in effect.with.iter().take(MAX_WITH).enumerate() {
                let path = format!("effects.{name}.with[{index}]");
                match self.effects.get(other) {
                    None => found.push(Diagnostic::new(
                        "unknown_effect",
                        path,
                        format!("`effects` has no `{other}`"),
                        "Add it to `effects`, or use a name from there.",
                    )),
                    Some(it) if !it.with.is_empty() => found.push(Diagnostic::new(
                        "effect_with_others",
                        path,
                        format!("`{other}` has a `with` of its own"),
                        format!("Name in `effects.{name}.with` all that it shows."),
                    )),
                    Some(_) => {}
                }
            }
        }
    }

    pub(crate) fn check_emitters(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().take(MAX_ENTITIES).enumerate() {
            let Some(emitter) = &entity.emitter else { continue };
            if !self.effects.contains_key(&emitter.effect) {
                found.push(Diagnostic::new(
                    "unknown_effect",
                    format!("entities[{index}].emitter.effect"),
                    format!("`effects` has no `{}`", emitter.effect),
                    "Add it to `effects`, or use a name from there.",
                ));
            }
        }
    }
}
