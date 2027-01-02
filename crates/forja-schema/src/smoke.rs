use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{MAX_ENTITIES, check_color};
use crate::{Diagnostic, Scene, Space};

/// Smallest and largest space that one smoke fills, in cubic metres.
const MIN_VOLUME: f32 = 0.5;
const MAX_VOLUME: f32 = 1_000.0;
/// Most space that all the smoke of a scene fills together.
pub(crate) const MAX_SCENE_VOLUME: f32 = 4_000.0;
/// Shortest and longest time, in seconds.
const MIN_SECONDS: f32 = 0.1;
const MAX_SECONDS: f32 = 3_600.0;
/// Smallest and largest distance that a smoke lets see, in metres.
const MIN_VISIBILITY: f32 = 0.1;
const MAX_VISIBILITY: f32 = 100.0;

/// Smoke that comes out of the centre of an entity and fills the space around it, such as that of a
/// smoke grenade. What has `fixed` physics stops it, and so do `kinematic` boxes, such as a door: it
/// fills a room and leaves it through its doors. It is part of the game: the rules can ask what it
/// hides and open holes in it, and it is the same for every player.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Smoke {
    /// Cubic metres that it fills: 200 is a ball of 7 metres, or a room of 10 x 8 x 2.5. It goes 16
    /// metres away at most.
    #[schemars(range(min = MIN_VOLUME, max = MAX_VOLUME))]
    pub volume: f32,
    /// Seconds from its start until nothing is left. It fades in the last quarter.
    #[schemars(range(min = MIN_SECONDS, max = MAX_SECONDS))]
    pub life: f32,
    /// Seconds that it takes to come out. A small number is a grenade, and a large one a fire.
    #[serde(default = "one")]
    #[schemars(range(min = MIN_SECONDS, max = MAX_SECONDS))]
    pub fill: f32,
    /// Metres of smoke behind which almost nothing is seen.
    #[serde(default = "one")]
    #[schemars(range(min = MIN_VISIBILITY, max = MAX_VISIBILITY))]
    pub visibility: f32,
    /// Its colour, which the light of the scene falls on.
    #[serde(default = "grey")]
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: [f32; 3],
    /// The tick when it starts. Until then there is nothing. Another one starts it again.
    #[serde(default)]
    pub start: u64,
}

fn one() -> f32 {
    1.0
}

fn grey() -> [f32; 3] {
    [0.6; 3]
}

impl Smoke {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        check_color(&format!("{path}.color"), self.color, found);
        let seconds = MIN_SECONDS..=MAX_SECONDS;
        let numbers = [
            ("volume", self.volume, MIN_VOLUME..=MAX_VOLUME, "cubic metres"),
            ("life", self.life, seconds.clone(), "seconds"),
            ("fill", self.fill, seconds, "seconds"),
            ("visibility", self.visibility, MIN_VISIBILITY..=MAX_VISIBILITY, "metres"),
        ];
        for (field, value, range, unit) in numbers {
            if !range.contains(&value) {
                found.push(Diagnostic::new(
                    "bad_smoke",
                    format!("{path}.{field}"),
                    format!("{value} is outside {} to {} {unit}", range.start(), range.end()),
                    "The command `schema scene` describes each field of a smoke.",
                ));
            }
        }
    }
}

impl Scene {
    /// Checks the smoke of the entities, and that something can stop it.
    pub(crate) fn check_smoke(&self, found: &mut Vec<Diagnostic>) {
        let entities = self.entities.iter().take(MAX_ENTITIES).enumerate();
        let smokes = entities.filter_map(|(index, entity)| Some((index, entity.smoke.as_ref()?)));
        let mut volume = 0.0;
        for (index, smoke) in smokes {
            let path = format!("entities[{index}].smoke");
            smoke.validate(&path, found);
            volume += smoke.volume;
            if self.physics.as_ref().is_none_or(|physics| physics.space != Space::Full) {
                found.push(Diagnostic::new(
                    "smoke_without_physics",
                    path,
                    "nothing can stop the smoke, because the scene has no 3D physics",
                    "Add \"physics\": {\"space\": \"3d\"} to the scene and `physics` to its walls.",
                ));
            }
        }
        if volume > MAX_SCENE_VOLUME {
            found.push(Diagnostic::new(
                "too_much_smoke",
                "entities",
                format!("{volume} cubic metres of smoke, the limit is {MAX_SCENE_VOLUME}"),
                "Give smoke to fewer entities, or a smaller `volume`.",
            ));
        }
    }
}
