use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Diagnostic, Entity, Scene};

/// Furthest layer to the front and to the back.
pub const MAX_LAYER: i32 = 1_000;

/// How the sprite, the puppet, the map, the particles or the label of an entity go over what is behind.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Paint {
    /// Higher layers are drawn over lower ones, wherever they are. Everything that says no layer is
    /// in 0, 3D things too. In the same layer, what is nearer to the camera goes over the rest.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = -MAX_LAYER, max = MAX_LAYER))]
    pub layer: i32,
    /// How much of the sprite or the map is seen, from 0, nothing, to 1.
    #[serde(default = "whole", skip_serializing_if = "is_whole")]
    #[schemars(range(min = 0, max = 1))]
    pub opacity: f32,
    /// What the colours of the sprite or the map do to what is behind.
    #[serde(default, skip_serializing_if = "Blend::is_over")]
    pub blend: Blend,
}

/// What a colour does to the one behind it.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    /// Hides it.
    #[default]
    Over,
    /// Adds its light, as fire, magic or a ray of light. Black does nothing.
    Add,
    /// Darkens it, as a shadow or a stain. White does nothing.
    Multiply,
    /// Makes it lighter without going beyond white, as mist or a reflection. Black does nothing.
    Screen,
}

impl Default for Paint {
    fn default() -> Self {
        Self { layer: 0, opacity: 1.0, blend: Blend::Over }
    }
}

impl Paint {
    /// Whether it says nothing, so a scene does not need to write it.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Blend {
    fn is_over(&self) -> bool {
        *self == Self::Over
    }
}

fn whole() -> f32 {
    1.0
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for a reference")]
fn is_whole(opacity: &f32) -> bool {
    *opacity == 1.0
}

#[allow(clippy::trivially_copy_pass_by_ref, reason = "serde asks for a reference")]
fn is_zero(layer: &i32) -> bool {
    *layer == 0
}

impl Scene {
    /// Checks how each entity is painted.
    pub(crate) fn check_paint(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            if !entity.paint.is_default() {
                entity.check_paint(&format!("entities[{index}].paint"), found);
            }
        }
    }
}

impl Entity {
    fn check_paint(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let Paint { layer, opacity, blend } = self.paint;
        if !(-MAX_LAYER..=MAX_LAYER).contains(&layer) {
            found.push(Diagnostic::new(
                "bad_layer",
                format!("{path}.layer"),
                format!("{layer} is outside -{MAX_LAYER} to {MAX_LAYER}"),
                "Use small numbers, such as -1 for the background and 1 for the front.",
            ));
        }
        if !(0.0..=1.0).contains(&opacity) {
            found.push(Diagnostic::new(
                "bad_opacity",
                format!("{path}.opacity"),
                format!("{opacity} is outside 0 to 1"),
                "Use 1 to see all of it, or 0.5 for half.",
            ));
        }
        let has_image = self.sprite.is_some() || self.puppet.is_some() || self.map.is_some();
        if !has_image && self.emitter.is_none() && self.label.is_none() {
            found.push(Diagnostic::new(
                "nothing_to_paint",
                path,
                "it has no `sprite`, `puppet`, `map`, `emitter` or `label`",
                "Remove `paint`: shapes and models are always in layer 0 and hide what is behind.",
            ));
        } else if !has_image && (opacity != 1.0 || !blend.is_over()) {
            found.push(Diagnostic::new(
                "nothing_to_paint",
                path,
                "only a `sprite`, a `puppet` or a `map` has `opacity` and `blend`",
                "Keep `layer`. Particles have `opacity` and `adds_light` in their effect.",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{MAX_SMOOTH_CELLS, parse_scene};

    fn scene(entity: Value) -> Value {
        let mut thing =
            json!({"id": "a", "position": [0, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1]});
        for (field, value) in entity.as_object().unwrap() {
            thing[field] = value.clone();
        }
        json!({
            "format": 1, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 4}},
            "sheets": {"s": {"image": "a.png", "cell": [4, 4],
                             "animations": {"still": {"cells": [0]}}}},
            "effects": {"e": {"count": 1, "life": 1, "size": [1, 1],
                              "color": [[1, 1, 1], [1, 1, 1]]}},
            "entities": [thing]
        })
    }

    fn mistakes(scene: &Value) -> Vec<(String, String)> {
        let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
        found.into_iter().map(|it| (it.code.to_string(), it.path)).collect()
    }

    #[test]
    fn paint_is_left_out_when_it_says_nothing_and_every_field_is_optional() {
        let sprite = json!({"sheet": "s", "animation": "still"});
        let read = |entity: Value| parse_scene(&scene(entity).to_string()).unwrap();
        let plain = read(json!({"sprite": sprite}));
        assert_eq!(plain.entities[0].paint, Paint::default());
        assert!(!serde_json::to_string(&plain).unwrap().contains("paint"));
        let light = read(json!({"sprite": sprite, "paint": {"blend": "add"}}));
        assert_eq!(light.entities[0].paint, Paint { blend: Blend::Add, ..Paint::default() });
        let written = serde_json::to_value(light.entities[0].paint).unwrap();
        assert_eq!(written, json!({"blend": "add"}));
    }

    #[test]
    fn says_what_is_wrong_in_the_paint() {
        let sprite = json!({"sheet": "s", "animation": "still"});
        let emitter = json!({"effect": "e"});
        let cases = [
            (json!({"sprite": sprite, "paint": {"layer": -1000, "opacity": 0}}), None),
            (json!({"emitter": emitter, "paint": {"layer": 3}}), None),
            (
                json!({"sprite": sprite, "paint": {"layer": 1001}}),
                Some(("bad_layer", "entities[0].paint.layer")),
            ),
            (
                json!({"sprite": sprite, "paint": {"opacity": 1.5}}),
                Some(("bad_opacity", "entities[0].paint.opacity")),
            ),
            (json!({"paint": {"layer": 1}}), Some(("nothing_to_paint", "entities[0].paint"))),
            (
                json!({"emitter": emitter, "paint": {"blend": "add"}}),
                Some(("nothing_to_paint", "entities[0].paint")),
            ),
        ];
        for (entity, expected) in cases {
            let expected: Vec<_> =
                expected.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
            assert_eq!(mistakes(&scene(entity.clone())), expected, "{entity}");
        }
    }

    #[test]
    fn a_smooth_sheet_has_a_limit_of_different_cells() {
        let with = |smooth: bool, count: usize| {
            let mut scene = scene(json!({}));
            let half = count / 2;
            scene["sheets"]["s"]["smooth"] = json!(smooth);
            // Those that both show count once.
            scene["sheets"]["s"]["animations"] = json!({
                "a": {"cells": (0..=half).collect::<Vec<_>>()},
                "b": {"cells": (half..count).collect::<Vec<_>>()}});
            mistakes(&scene)
        };
        assert_eq!(with(true, MAX_SMOOTH_CELLS), []);
        assert_eq!(with(false, MAX_SMOOTH_CELLS + 1), []);
        let expected = ("too_many_smooth_cells".to_string(), "sheets.s.animations".to_string());
        assert_eq!(with(true, MAX_SMOOTH_CELLS + 1), [expected]);
    }
}
