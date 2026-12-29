use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{MAX_COORDINATE, check_coordinates};
use crate::{Camera, Diagnostic, Projection, Scene};

/// Slowest camera, in seconds.
const MAX_SMOOTH: f32 = 10.0;

/// The camera goes where an entity goes. It keeps the direction and the distance that `position` and
/// `target` of the camera have, and looks at the entity from the first picture.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    /// Id of the entity. When it is removed the camera stays where it is.
    pub entity: String,
    /// Metres from the entity to what the camera looks at, such as `[0, 1, 0]` to see more above.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(inner(range(min = -MAX_COORDINATE, max = MAX_COORDINATE)))]
    pub offset: [f32; 3],
    /// Seconds that the camera is behind an entity that goes at a steady speed. With 0 it is never
    /// behind.
    #[serde(default = "a_little")]
    #[schemars(range(min = 0, max = MAX_SMOOTH))]
    pub smooth: f32,
    /// Width and height in metres of a box in the middle of the picture, inside which the entity
    /// moves without the camera.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(inner(range(min = 0, max = MAX_COORDINATE)))]
    pub free: [f32; 2],
    /// What the picture never leaves, usually the level. Only for a 2D camera.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limits: Option<ViewLimits>,
}

/// A rectangle of the level, in metres. A picture larger than it shows it in its middle.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewLimits {
    /// Its lowest x and y.
    pub low: [f32; 2],
    /// Its highest x and y.
    pub high: [f32; 2],
}

fn a_little() -> f32 {
    0.2
}

fn is_zero<const N: usize>(numbers: &[f32; N]) -> bool {
    numbers.iter().all(|it| *it == 0.0)
}

impl Camera {
    /// Whether it sees the level as a 2D game does: orthographic and straight towards -z.
    pub fn is_flat(&self) -> bool {
        let ([x, y, z], [to_x, to_y, to_z]) = (self.position, self.target);
        matches!(self.projection, Projection::Orthographic { .. })
            && x == to_x
            && y == to_y
            && z > to_z
    }
}

impl Scene {
    pub(crate) fn check_follow(&self, found: &mut Vec<Diagnostic>) {
        let Some(follow) = &self.follow else { return };
        if !self.entities.iter().any(|it| it.id == follow.entity) {
            found.push(Diagnostic::new(
                "unknown_entity",
                "follow.entity",
                format!("there is no entity with id `{}`", follow.entity),
                "Use the `id` of an entity of this scene.",
            ));
        }
        check_coordinates("follow.offset", &follow.offset, found);
        if !(0.0..=MAX_SMOOTH).contains(&follow.smooth) {
            found.push(Diagnostic::new(
                "bad_smooth",
                "follow.smooth",
                format!("{} is outside 0 to {MAX_SMOOTH}", follow.smooth),
                "Use seconds, such as 0.2.",
            ));
        }
        if !follow.free.iter().all(|side| (0.0..=MAX_COORDINATE).contains(side)) {
            found.push(Diagnostic::new(
                "bad_free",
                "follow.free",
                format!("each side must be between 0 and {MAX_COORDINATE}"),
                "Use the width and height of the box in metres, such as [2, 1].",
            ));
        }
        let Some(ViewLimits { low, high }) = follow.limits else { return };
        let is_right = |(low, high): (f32, f32)| {
            low < high && low >= -MAX_COORDINATE && high <= MAX_COORDINATE
        };
        if !low.into_iter().zip(high).all(is_right) {
            found.push(Diagnostic::new(
                "bad_limits",
                "follow.limits",
                format!("`low` must be below `high`, both within {MAX_COORDINATE} metres"),
                "Use the lowest and the highest x and y of the level, such as {\"low\": [0, 0], \"high\": [40, 12]}.",
            ));
        }
        if !self.camera.is_flat() {
            found.push(needs_flat_camera("follow.limits"));
        }
    }
}

pub(crate) fn needs_flat_camera(path: impl Into<String>) -> Diagnostic {
    Diagnostic::new(
        "needs_2d_camera",
        path,
        "it only works with an orthographic camera that looks straight towards -z",
        "Give `camera.position` and `camera.target` the same x and y, with a higher z in `position`, \
         or remove it.",
    )
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::parse_scene;

    fn scene() -> Value {
        json!({"format": 1, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 20], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 9}},
            "follow": {"entity": "hero", "limits": {"low": [0, 0], "high": [40, 12]}},
            "sheets": {"a": {"image": "a.png", "cell": [8, 8], "animations": {"far": {"cells": [0]}}}},
            "entities": [
                {"id": "hero", "position": [0, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1]},
                {"id": "hills", "position": [0, 0, -9], "size": [16, 9, 1], "color": [1, 1, 1],
                 "sprite": {"sheet": "a", "animation": "far"},
                 "backdrop": {"speed": [0.5, 1], "repeat": [true, false], "drift": [-1, 0]}}]})
    }

    #[test]
    fn says_where_each_mistake_of_the_camera_and_the_backdrops_is() {
        let read = parse_scene(&scene().to_string()).unwrap();
        assert_eq!(read.follow.as_ref().unwrap().smooth, 0.2);
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);

        let backdrop = "entities[1].backdrop";
        let cases = [
            ("/follow/entity", json!("nobody"), "unknown_entity", "follow.entity"),
            ("/follow/smooth", json!(-1), "bad_smooth", "follow.smooth"),
            ("/follow/offset", json!([0, 1e9, 0]), "out_of_range", "follow.offset"),
            ("/follow/free", json!([1, -1]), "bad_free", "follow.free"),
            ("/follow/limits/high", json!([40, 0]), "bad_limits", "follow.limits"),
            ("/entities/1/backdrop/speed", json!([-1, 1]), "bad_backdrop_speed", "speed"),
            ("/entities/1/backdrop/drift", json!([1e6, 0]), "bad_drift", "drift"),
            ("/entities/1/backdrop/drift", json!([0, 1]), "drift_without_repeat", "drift"),
            ("/entities/1/size", json!([0.1, 9, 1]), "tiny_backdrop", "repeat"),
            ("/entities/1/sprite", json!(null), "bad_backdrop", ""),
            ("/entities/1/rotation", json!([0, 0, 5]), "bad_backdrop", ""),
            ("/entities/1/physics", json!({"motion": "fixed"}), "bad_backdrop", ""),
        ];
        for (pointer, value, code, path) in cases {
            let mut wrong = scene();
            let (parent, field) = pointer.rsplit_once('/').unwrap();
            wrong.pointer_mut(parent).unwrap()[field] = value;
            if field == "physics" {
                wrong["physics"] = json!({"space": "2d"});
            }
            let found = parse_scene(&wrong.to_string()).unwrap_err();
            let path = match path {
                "" => backdrop.to_string(),
                path if path.contains('.') => path.to_string(),
                path => format!("{backdrop}.{path}"),
            };
            let codes: Vec<_> = found.iter().map(|it| (it.code, it.path.clone())).collect();
            assert_eq!(codes, [(code, path)], "{pointer}");
        }

        let mut tilted = scene();
        tilted["camera"]["position"] = json!([0, 5, 20]);
        let found = parse_scene(&tilted.to_string()).unwrap_err();
        let paths: Vec<_> = found.iter().map(|it| (it.code, it.path.as_str())).collect();
        assert_eq!(paths, [("needs_2d_camera", "follow.limits"), ("needs_2d_camera", backdrop)]);
    }
}
