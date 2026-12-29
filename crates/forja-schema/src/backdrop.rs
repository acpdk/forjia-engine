use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::follow::needs_flat_camera;
use crate::{Diagnostic, Projection, Scene};

/// Fastest that a backdrop goes by, compared with the level.
const MAX_BACKDROP_SPEED: f32 = 10.0;
/// Fastest that a backdrop moves on its own, in metres per second.
const MAX_DRIFT: f32 = 1_000.0;
/// Most copies of a backdrop from the top to the bottom of the picture.
const MAX_COPIES_DOWN: f32 = 50.0;

/// Makes the sprite or the map of an entity a backdrop, such as mountains or clouds. It is seen at its
/// `position` when the camera looks there. Only the picture knows it: the rules see the entity still.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Backdrop {
    /// How fast it goes by to the sides and up and down, compared with the level: 0 stays still in
    /// the picture, as a far sky, 0.5 goes by at half the speed, 1 as the level, and more than 1 is
    /// nearer than the level.
    #[schemars(inner(range(min = 0, max = MAX_BACKDROP_SPEED)))]
    pub speed: [f32; 2],
    /// Whether it repeats without end to the sides, and up and down, each copy beside the one before.
    #[serde(default, skip_serializing_if = "is_never")]
    pub repeat: [bool; 2],
    /// Metres per second that it moves on its own to the right and up, such as clouds. It needs
    /// `repeat` there.
    #[serde(default, skip_serializing_if = "is_still")]
    #[schemars(inner(range(min = -MAX_DRIFT, max = MAX_DRIFT)))]
    pub drift: [f32; 2],
}

fn is_never(repeat: &[bool; 2]) -> bool {
    *repeat == [false; 2]
}

fn is_still(drift: &[f32; 2]) -> bool {
    *drift == [0.0; 2]
}

impl Scene {
    pub(crate) fn check_backdrops(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(backdrop) = &entity.backdrop else { continue };
            let path = format!("entities[{index}].backdrop");
            if !self.camera.is_flat() {
                found.push(needs_flat_camera(&path));
            }
            let problem = if entity.sprite.is_none() && entity.map.is_none() {
                Some(("the entity has neither `sprite` nor `map`", "Give it one of them."))
            } else if entity.physics.is_some() {
                Some((
                    "the entity has `physics`, but is not drawn where it collides",
                    "Keep one of them, or use one entity for each.",
                ))
            } else if entity.rotation != [0.0; 3] {
                Some(("a backdrop cannot be turned", "Remove `rotation`, or turn the image."))
            } else {
                None
            };
            if let Some((problem, fix)) = problem {
                found.push(Diagnostic::new("bad_backdrop", &path, problem, fix));
            }
            let height = match self.camera.projection {
                Projection::Orthographic { height } => height,
                Projection::Perspective { .. } => 0.0,
            };
            let [width, tall, _] = entity.size;
            let is_tiny = |(side, repeats): (f32, bool)| repeats && side * MAX_COPIES_DOWN < height;
            if [width, tall].into_iter().zip(backdrop.repeat).any(is_tiny) {
                found.push(Diagnostic::new(
                    "tiny_backdrop",
                    format!("{path}.repeat"),
                    format!(
                        "a side that repeats is smaller than 1/{MAX_COPIES_DOWN} of the picture"
                    ),
                    "Put several copies in one image or in a `map`, and give it their `size`.",
                ));
            }
            backdrop.validate(&path, found);
        }
    }
}

impl Backdrop {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        if !self.speed.iter().all(|it| (0.0..=MAX_BACKDROP_SPEED).contains(it)) {
            found.push(Diagnostic::new(
                "bad_backdrop_speed",
                format!("{path}.speed"),
                format!("each number must be between 0 and {MAX_BACKDROP_SPEED}"),
                "Use 0 for what never goes by, 0.5 for what is far and 1 for the level.",
            ));
        }
        if !self.drift.iter().all(|it| it.abs() <= MAX_DRIFT) {
            found.push(Diagnostic::new(
                "bad_drift",
                format!("{path}.drift"),
                format!("each number must be between -{MAX_DRIFT} and {MAX_DRIFT}"),
                "Use metres per second to the right and up, such as [-0.5, 0].",
            ));
        }
        if self.drift.iter().zip(self.repeat).any(|(drift, repeats)| *drift != 0.0 && !repeats) {
            found.push(Diagnostic::new(
                "drift_without_repeat",
                format!("{path}.drift"),
                "it would leave the picture and never come back",
                "Set `repeat` to true in the same direction, such as [true, false].",
            ));
        }
    }
}
