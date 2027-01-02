use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Diagnostic, Entity, MAX_DYNAMIC_SIZE, Scene};

/// Most pieces that one entity breaks into.
pub const MAX_PIECES: u32 = 64;
/// Most pieces of a scene when everything in it is broken.
pub const MAX_SCENE_PIECES: u32 = 10_000;
/// Weakest hit that may break something, in metres per second.
pub const MIN_HIT_SPEED: f32 = 0.2;
/// Strongest hit that something may need to break, in metres per second.
pub const MAX_HIT_SPEED: f32 = 400.0;
/// Longest time that pieces may stay before they are removed, in seconds.
pub const MAX_PIECE_SECONDS: f32 = 3_600.0;

/// How an entity breaks. Each piece is a new dynamic entity with the colour and the material of the
/// whole one, called like it with a number after: `crate-piece-0`. The rules see the event `broke`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Breaks {
    /// How many pieces, about: those smaller than a centimetre are left out.
    #[serde(default = "a_dozen")]
    #[schemars(range(min = 2, max = MAX_PIECES))]
    pub pieces: u32,
    /// The hit that breaks it: how much it changes the speed of the entity, or would if nothing
    /// held it, in metres per second. What falls from a height of `h` metres hits the floor at
    /// `sqrt(19.6 * h)`: 4.4 from one metre. What bounces counts up to twice. Without it, only the
    /// rules break the entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = MIN_HIT_SPEED, max = MAX_HIT_SPEED))]
    pub hit_speed: Option<f32>,
    /// Seconds until the pieces are removed; in the last half second they shrink. Without it they
    /// stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = MAX_PIECE_SECONDS))]
    pub lasts: Option<f32>,
}

impl Default for Breaks {
    fn default() -> Self {
        Self { pieces: a_dozen(), hit_speed: None, lasts: None }
    }
}

impl Breaks {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let mut check = |name: &str, value: f32, low: f32, high: f32| {
            if !(low..=high).contains(&value) {
                found.push(Diagnostic::new(
                    "out_of_range",
                    format!("{path}.{name}"),
                    format!("{value} is outside {low} to {high}"),
                    "Use a value inside the limits, or remove it for the usual one.",
                ));
            }
        };
        check("pieces", self.pieces as f32, 2.0, MAX_PIECES as f32);
        if let Some(speed) = self.hit_speed {
            check("hit_speed", speed, MIN_HIT_SPEED, MAX_HIT_SPEED);
        }
        if let Some(seconds) = self.lasts {
            check("lasts", seconds, 0.0, MAX_PIECE_SECONDS);
        }
    }
}

impl Entity {
    /// The field that is drawn instead of the shape, which is what breaks.
    fn drawn_instead(&self) -> Option<&'static str> {
        let fields = [
            ("model", self.model.is_some()),
            ("sprite", self.sprite.is_some()),
            ("puppet", self.puppet.is_some()),
            ("map", self.map.is_some()),
            ("land", self.land.is_some()),
            ("emitter", self.emitter.is_some()),
            ("lamp", self.lamp.is_some()),
            ("smoke", self.smoke.is_some()),
            ("room", self.room),
            ("water", self.water.is_some()),
            ("cloth", self.cloth.is_some()),
            ("hair", self.hair.is_some()),
        ];
        fields.into_iter().find(|(_, is_there)| *is_there).map(|(name, _)| name)
    }
}

impl Scene {
    pub(crate) fn check_breaks(&self, found: &mut Vec<Diagnostic>) {
        let mut total = 0_u32;
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(breaks) = &entity.breaks else { continue };
            let path = format!("entities[{index}].breaks");
            breaks.validate(&path, found);
            total = total.saturating_add(breaks.pieces);
            if entity.physics.is_none() {
                found.push(Diagnostic::new(
                    "breaks_without_physics",
                    &path,
                    "its pieces could not fall",
                    "Add `physics` to this entity, such as {\"motion\": \"fixed\"}.",
                ));
            }
            if let Some(field) = entity.drawn_instead() {
                found.push(Diagnostic::new(
                    "only_shapes_break",
                    &path,
                    format!("this entity has `{field}`, and only a shape breaks into pieces"),
                    format!("Remove `{field}`, or give it to another entity."),
                ));
            }
            if entity.size.iter().any(|side| *side > MAX_DYNAMIC_SIZE) {
                found.push(Diagnostic::new(
                    "too_large_to_break",
                    format!("entities[{index}].size"),
                    format!("what breaks has sides of {MAX_DYNAMIC_SIZE} metres at most"),
                    "Make it of several entities, so that only the part that is hit breaks.",
                ));
            }
        }
        if total > MAX_SCENE_PIECES {
            found.push(Diagnostic::new(
                "too_many_pieces",
                "entities",
                format!("everything breaks into {total} pieces, the limit is {MAX_SCENE_PIECES}"),
                "Use fewer `pieces`, or let fewer entities break.",
            ));
        }
    }
}

fn a_dozen() -> u32 {
    12
}
