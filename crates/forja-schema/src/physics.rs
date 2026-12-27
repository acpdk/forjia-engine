use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::scene::Scene;
use crate::shape::only_a_name;

/// Strongest gravity along each axis, in metres per second squared.
pub const MAX_GRAVITY: f32 = 1_000.0;
/// Smallest side of an entity that collides, in metres; the solver works with millimetres.
pub const MIN_SOLID_SIZE: f32 = 0.01;
/// Largest side of an entity that collides, in metres.
pub const MAX_SOLID_SIZE: f32 = 10_000.0;
/// Heaviest material, in kilograms per cubic metre.
pub const MAX_DENSITY: f32 = 100_000.0;
/// Lightest material, in kilograms per cubic metre.
pub const MIN_DENSITY: f32 = 0.01;
/// Highest friction.
pub const MAX_FRICTION: f32 = 10.0;

/// Collisions and forces of a level.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScenePhysics {
    /// `2d` moves entities in x and y and turns them around z: `z` and depth only change the
    /// picture. `3d` moves and turns them in every direction.
    #[serde(deserialize_with = "only_a_name")]
    pub space: Space,
    /// Acceleration of everything that falls, in metres per second squared. A game seen from above
    /// uses `[0, 0, 0]` in `2d`.
    #[serde(default = "gravity_of_the_earth")]
    #[schemars(inner(range(min = -MAX_GRAVITY, max = MAX_GRAVITY)))]
    pub gravity: [f32; 3],
}

/// How many directions things move in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub enum Space {
    /// In x and y.
    #[serde(rename = "2d")]
    Flat,
    /// In x, y and z.
    #[serde(rename = "3d")]
    Full,
}

/// How an entity collides. Its `shape`, `size` and `rotation` are what it collides with.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntityPhysics {
    /// What moves it.
    #[serde(deserialize_with = "only_a_name")]
    pub motion: Motion,
    /// Notices what touches it without stopping it, such as a coin or a goal.
    #[serde(default)]
    pub sensor: bool,
    /// Kilograms per cubic metre, 1000 for water. In `2d` everything is one metre deep.
    #[serde(default = "density_of_water")]
    #[schemars(range(min = MIN_DENSITY, max = MAX_DENSITY))]
    pub density: f32,
    /// 0 slides like ice and 1 grips like rubber. Two entities that touch use their average.
    #[serde(default = "half")]
    #[schemars(range(min = 0, max = MAX_FRICTION))]
    pub friction: f32,
    /// Share of its speed an entity keeps when it bounces, 0 to 1. Of two entities that touch,
    /// the highest counts.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub bounce: f32,
    /// Whether collisions can turn it; `false` keeps a character upright.
    #[serde(default = "yes")]
    pub turns: bool,
    /// Never passes through a thin entity, however fast it goes, such as a bullet. Costs more.
    #[serde(default)]
    pub fast: bool,
}

/// What moves an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// Nothing: floors and walls.
    Fixed,
    /// Only the velocity the rules give it: it pushes others and nothing pushes it, such as a
    /// lift.
    Kinematic,
    /// Gravity, collisions and the velocity the rules give it.
    Dynamic,
}

impl EntityPhysics {
    /// The usual values for what is not said.
    pub fn new(motion: Motion) -> Self {
        Self {
            motion,
            sensor: false,
            density: density_of_water(),
            friction: half(),
            bounce: 0.0,
            turns: true,
            fast: false,
        }
    }

    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let limits = [
            ("density", self.density, MIN_DENSITY..=MAX_DENSITY),
            ("friction", self.friction, 0.0..=MAX_FRICTION),
            ("bounce", self.bounce, 0.0..=1.0),
        ];
        for (name, value, limits) in limits {
            if !limits.contains(&value) {
                found.push(Diagnostic::new(
                    "out_of_range",
                    format!("{path}.physics.{name}"),
                    format!("{value} is outside {} to {}", limits.start(), limits.end()),
                    "Use a value inside the limits, or remove it for the usual one.",
                ));
            }
        }
    }
}

impl Scene {
    pub(crate) fn check_physics(&self, found: &mut Vec<Diagnostic>) {
        if let Some(physics) = &self.physics {
            physics.validate(found);
        }
        let space = self.physics.as_ref().map(|physics| physics.space);
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(physics) = &entity.physics else { continue };
            let path = format!("entities[{index}]");
            physics.validate(&path, found);
            if space.is_none() {
                found.push(Diagnostic::new(
                    "scene_without_physics",
                    format!("{path}.physics"),
                    "the scene does not say how its physics work",
                    "Add \"physics\": {\"space\": \"3d\"} or {\"space\": \"2d\"} to the scene.",
                ));
            }
            let [around_x, around_y, _] = entity.rotation;
            if space == Some(Space::Flat) && (around_x != 0.0 || around_y != 0.0) {
                found.push(Diagnostic::new(
                    "turned_out_of_the_plane",
                    format!("{path}.rotation"),
                    "in 2d an entity that collides only turns around z",
                    "Use [0, 0, degrees].",
                ));
            }
            if !entity.size.iter().all(|side| (MIN_SOLID_SIZE..=MAX_SOLID_SIZE).contains(side)) {
                found.push(Diagnostic::new(
                    "bad_solid_size",
                    format!("{path}.size"),
                    format!(
                        "the sides of what collides go from {MIN_SOLID_SIZE} to {MAX_SOLID_SIZE}"
                    ),
                    "Change the size, or remove `physics` from this entity.",
                ));
            }
        }
    }
}

impl ScenePhysics {
    fn validate(&self, found: &mut Vec<Diagnostic>) {
        if !self.gravity.iter().all(|axis| axis.abs() <= MAX_GRAVITY) {
            found.push(Diagnostic::new(
                "out_of_range",
                "physics.gravity",
                format!("every number must be between -{MAX_GRAVITY} and {MAX_GRAVITY}"),
                "Use metres per second squared, such as [0, -9.81, 0].",
            ));
        }
        if self.space == Space::Flat && self.gravity[2] != 0.0 {
            found.push(Diagnostic::new(
                "gravity_out_of_the_plane",
                "physics.gravity",
                "in 2d nothing moves along z",
                "Use 0 as the third number.",
            ));
        }
    }
}

fn gravity_of_the_earth() -> [f32; 3] {
    [0.0, -9.81, 0.0]
}

fn density_of_water() -> f32 {
    1_000.0
}

fn half() -> f32 {
    0.5
}

fn yes() -> bool {
    true
}
