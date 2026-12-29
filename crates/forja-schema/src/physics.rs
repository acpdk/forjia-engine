use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::Scene;
use crate::shape::only_a_name;
use crate::{Diagnostic, Entity, Shape, TileMap};

/// Strongest gravity along each axis, in metres per second squared.
pub const MAX_GRAVITY: f32 = 1_000.0;
/// Smallest side of an entity that collides, in metres; the solver works with millimetres.
pub const MIN_SOLID_SIZE: f32 = 0.01;
/// Largest side of an entity that collides, in metres.
pub const MAX_SOLID_SIZE: f32 = 10_000.0;
/// Largest side of a dynamic entity, in metres; the mass of a larger one breaks 32-bit floats.
pub const MAX_DYNAMIC_SIZE: f32 = 1_000.0;
/// Most pairs of entities that may start inside each other; each one costs time and memory.
pub const MAX_OVERLAPS: usize = 10_000;
/// Most tiles in the maps that collide, also the empty ones, adding those of every entity with
/// `physics`; one entity can use the largest map.
pub const MAX_SOLID_TILES: usize = 1_048_576;
/// Heaviest material, in kilograms per cubic metre; the heaviest metal has 22,600.
pub const MAX_DENSITY: f32 = 25_000.0;
/// Lightest material, in kilograms per cubic metre.
pub const MIN_DENSITY: f32 = 0.01;
/// Highest friction.
pub const MAX_FRICTION: f32 = 10.0;
/// Highest step that a character may climb, in metres.
pub const MAX_STEP: f32 = 100.0;
/// Steepest ground that a character may walk on, in degrees.
pub const MAX_SLOPE: f32 = 89.0;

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

/// How an entity collides. Its `shape`, `size` and `rotation` are what it collides with. If it has a
/// `map`, every tile that is not empty is a box instead of its `shape`. It must be `fixed` or
/// `kinematic`, and two maps never notice each other.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntityPhysics {
    /// What moves it.
    #[serde(deserialize_with = "only_a_name")]
    pub motion: Motion,
    /// Notices what touches it without stopping it, such as a coin or a goal.
    /// Two `fixed` entities never notice each other.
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
    /// Whether collisions can turn it; `false` keeps a character upright. Rules still can.
    #[serde(default = "yes")]
    pub turns: bool,
    /// Looks ahead so that it does not pass through something thin, such as a bullet and a wall.
    /// Only for `dynamic`, and it does not notice what comes towards it fast. Costs more.
    #[serde(default)]
    pub fast: bool,
    /// What it climbs, only with `"motion": "character"`. Without it, the usual steps and slopes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<Character>,
    /// Collides with its `model` as it is drawn, and not with its `shape`. Only in `3d`, for a model that
    /// is a `.made` file. What is `dynamic` collides with up to 16 solids that fill the model, and the
    /// rest with its surface. For something simple, a `shape` costs less.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub as_model: bool,
}

/// What a character climbs without a jump.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Character {
    /// Highest step that it climbs, and that it goes down without falling, in metres. 0 climbs none.
    #[serde(default = "usual_step")]
    #[schemars(range(min = 0, max = MAX_STEP))]
    pub step: f32,
    /// Steepest ground that it walks on, in degrees: 0 is flat. It slides down what is steeper.
    #[serde(default = "usual_slope")]
    #[schemars(range(min = 0, max = MAX_SLOPE))]
    pub slope: f32,
}

/// The usual step and slope of a person.
impl Default for Character {
    fn default() -> Self {
        Self { step: usual_step(), slope: usual_slope() }
    }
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
    /// A person or an animal that walks, for the player and the enemies. The rules give it a
    /// velocity along the ground, and up to jump. It goes along walls, climbs steps and slopes,
    /// falls, is carried by what it stands on, and pushes what is not much heavier. Collisions
    /// never turn it. `World::ground_under` says what it stands on.
    Character,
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
            character: None,
            as_model: false,
        }
    }

    /// What cannot be simulated in an entity called `path` with this shape or, if it has one, this
    /// map.
    pub fn mistakes(
        &self,
        path: &str,
        shape: Shape,
        size: [f32; 3],
        map: Option<&TileMap>,
    ) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        shape.check_size(path, size, &mut found);
        self.check_values(path, &mut found);
        self.check_solid_size(path, size, &mut found);
        if let Some(map) = map {
            self.check_map(path, size, map, &mut found);
        }
        found
    }

    fn check_map(&self, path: &str, size: [f32; 3], map: &TileMap, found: &mut Vec<Diagnostic>) {
        if self.falls() {
            found.push(Diagnostic::new(
                "map_is_dynamic",
                format!("{path}.physics.motion"),
                "nothing can push a tile map",
                "Use \"fixed\", or \"kinematic\" for a map that the rules move.",
            ));
        }
        let [width, height, _] = map.tile_size(size);
        if width.min(height) < MIN_SOLID_SIZE {
            found.push(Diagnostic::new(
                "bad_solid_size",
                format!("{path}.size"),
                format!("its tiles are {width} x {height}, and {MIN_SOLID_SIZE} is the smallest that collides"),
                "Make `size` larger: it is the size of the whole map.",
            ));
        }
    }

    fn falls(&self) -> bool {
        matches!(self.motion, Motion::Dynamic | Motion::Character)
    }

    fn check_solid_size(&self, path: &str, size: [f32; 3], found: &mut Vec<Diagnostic>) {
        let largest = if self.falls() { MAX_DYNAMIC_SIZE } else { MAX_SOLID_SIZE };
        if !size.iter().all(|side| (MIN_SOLID_SIZE..=largest).contains(side)) {
            found.push(Diagnostic::new(
                "bad_solid_size",
                format!("{path}.size"),
                format!("every side must be from {MIN_SOLID_SIZE} to {largest} to collide"),
                "Change the size, or remove `physics` from this entity.",
            ));
        }
    }

    fn check_values(&self, path: &str, found: &mut Vec<Diagnostic>) {
        if self.fast && self.motion != Motion::Dynamic {
            found.push(Diagnostic::new(
                "fast_is_for_dynamic",
                format!("{path}.physics.fast"),
                "only a dynamic entity can look ahead",
                "Remove `fast`, or use \"motion\": \"dynamic\".",
            ));
        }
        if self.character.is_some() && self.motion != Motion::Character {
            found.push(Diagnostic::new(
                "not_a_character",
                format!("{path}.physics.character"),
                "only an entity with \"motion\": \"character\" climbs",
                "Remove `character`, or use \"motion\": \"character\".",
            ));
        }
        if self.as_model && self.motion == Motion::Character {
            found.push(Diagnostic::new(
                "character_as_model",
                format!("{path}.physics.as_model"),
                "a character walks with its shape",
                "Remove `as_model`, and use \"shape\": \"capsule\".",
            ));
        }
        let Character { step, slope } = self.character.clone().unwrap_or_default();
        let limits = [
            ("character.step", step, 0.0..=MAX_STEP),
            ("character.slope", slope, 0.0..=MAX_SLOPE),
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
            physics.check_values(&path, found);
            physics.check_solid_size(&path, entity.size, found);
            if let Some(map) = entity.map.as_ref().and_then(|name| self.maps.get(name)) {
                physics.check_map(&path, entity.size, map, found);
            }
            if physics.as_model {
                self.check_as_model(&path, entity, space, found);
            }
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
        }
        self.check_solid_tiles(found);
        if has_too_many_overlaps(self) {
            found.push(Diagnostic::new(
                "too_many_overlaps",
                "entities",
                format!("more than {MAX_OVERLAPS} pairs of entities start inside each other, where a thing that breaks counts once for each piece and each tile near an entity as a tenth"),
                "Leave space between the entities that collide, or use larger tiles.",
            ));
        }
    }

    fn check_as_model(
        &self,
        path: &str,
        entity: &Entity,
        space: Option<Space>,
        found: &mut Vec<Diagnostic>,
    ) {
        let file = entity.model.as_ref().and_then(|name| self.models.get(name));
        let is_made =
            |file: &String| file.split('?').next().is_some_and(|it| it.ends_with(".made"));
        let (message, fix) = if entity.map.is_some() {
            ("it collides with its `map`", "Remove `as_model`, or the map.")
        } else if entity.breaks.is_some() {
            ("only a `shape` breaks", "Remove `as_model`, or `breaks`.")
        } else if space == Some(Space::Flat) {
            ("in 2d nothing collides as a model", "Remove `as_model`, or use \"space\": \"3d\".")
        } else if !file.is_some_and(is_made) {
            (
                "it needs a `model` whose file is a program, such as `rock.made`",
                "Remove `as_model` to collide with its `shape`, or describe the model in a .made file.",
            )
        } else {
            return;
        };
        let at = format!("{path}.physics.as_model");
        found.push(Diagnostic::new("cannot_be_as_model", at, message, fix));
    }

    fn check_solid_tiles(&self, found: &mut Vec<Diagnostic>) {
        let sizes: BTreeMap<&str, (usize, usize)> =
            self.maps.iter().map(|(name, map)| (name.as_str(), map.size())).collect();
        let solid = self.entities.iter().filter(|entity| entity.physics.is_some());
        let tiles = solid.filter_map(|entity| sizes.get(entity.map.as_deref()?));
        let total = tiles.fold(0_usize, |total, (columns, rows)| {
            total.saturating_add(columns.saturating_mul(*rows))
        });
        if total > MAX_SOLID_TILES {
            found.push(Diagnostic::new(
                "too_many_solid_tiles",
                "entities",
                format!("the maps that collide have {total} tiles, the limit is {MAX_SOLID_TILES}"),
                "Use smaller maps, and remove `physics` from those that only decorate.",
            ));
        }
    }
}

/// The space an entity takes, as its lowest and highest corner, and what it is.
struct Limits {
    low: [f32; 3],
    high: [f32; 3],
    is_fixed: bool,
    /// How many things it is once broken.
    pieces: usize,
    grid: Option<Grid>,
}

/// The tiles of an entity with a map: how many columns and rows, and the size of each tile.
struct Grid {
    count: [f32; 2],
    tile: [f32; 2],
    is_turned: bool,
}

impl Grid {
    /// How many tiles something may reach, when it shares a space of this size with the map.
    fn tiles_in(&self, [width, height, depth]: [f32; 3]) -> usize {
        let longest = (width * width + height * height + depth * depth).sqrt();
        let sides = if self.is_turned { [longest; 2] } else { [width, height] };
        let along = |side: f32, tile: f32, count: f32| ((side / tile).ceil() + 1.0).min(count);
        let [columns, rows] = self.count;
        let columns = along(sides[0], self.tile[0], columns);
        (columns * along(sides[1], self.tile[1], rows)) as usize
    }
}

impl Limits {
    fn never_notices(&self, other: &Self) -> bool {
        (self.is_fixed && other.is_fixed) || (self.grid.is_some() && other.grid.is_some())
    }

    fn shares_space_with(&self, other: &Self) -> bool {
        let is_below = |low: &[f32; 3], high: &[f32; 3]| low.iter().zip(high).all(|(l, h)| l < h);
        is_below(&self.low, &other.high) && is_below(&other.low, &self.high)
    }

    /// What a pair that shares space costs once it breaks. Each piece of one only reaches a few of
    /// the other. With a map it also depends on the tiles near the other one.
    fn cost_with(&self, other: &Self) -> usize {
        let more = self.pieces.saturating_add(other.pieces).saturating_sub(2);
        self.cost_whole(other).saturating_add(more.saturating_mul(PAIR))
    }

    fn cost_whole(&self, other: &Self) -> usize {
        let Some(grid) = self.grid.as_ref().or(other.grid.as_ref()) else { return PAIR };
        let (highs, lows) = (self.high.iter().zip(other.high), self.low.iter().zip(other.low));
        let mut shared = [0.0; 3];
        for (side, ((high, other_high), (low, other_low))) in shared.iter_mut().zip(highs.zip(lows))
        {
            *side = high.min(other_high) - low.max(other_low);
        }
        grid.tiles_in(shared)
    }
}

/// What two entities that start inside each other cost, when a tile costs 1.
const PAIR: usize = 10;

/// Adds what the pairs that share space cost, except those that never collide.
fn has_too_many_overlaps(scene: &Scene) -> bool {
    let limits_of = |entity: &Entity| limits(entity, scene);
    let mut limits: Vec<Limits> = scene.entities.iter().filter_map(limits_of).collect();
    limits.sort_by(|one, other| one.low[0].total_cmp(&other.low[0]));
    let mut cost = 0_usize;
    for (index, one) in limits.iter().enumerate() {
        let next = limits.iter().skip(index.saturating_add(1));
        let near = next.take_while(|other| other.low[0] < one.high[0]);
        let inside = near.filter(|other| !one.never_notices(other) && one.shares_space_with(other));
        cost = inside.map(|other| one.cost_with(other)).fold(cost, usize::saturating_add);
        if cost > MAX_OVERLAPS.saturating_mul(PAIR) {
            return true;
        }
    }
    false
}

fn limits(entity: &Entity, scene: &Scene) -> Option<Limits> {
    /// Leaves out neighbours that only touch.
    const INSIDE: f32 = 0.49;
    let is_fixed = entity.physics.as_ref()?.motion == Motion::Fixed && entity.breaks.is_none();
    let pieces = entity.breaks.as_ref().map_or(1, |breaks| breaks.pieces as usize);
    let [width, height, depth] = entity.size;
    let half = if entity.rotation == [0.0; 3] {
        entity.size.map(|side| side * INSIDE)
    } else {
        [(width * width + height * height + depth * depth).sqrt() * INSIDE; 3]
    };
    let [x, y, z] = entity.position;
    let [half_x, half_y, half_z] = half;
    let is_flat = scene.physics.as_ref().is_some_and(|physics| physics.space == Space::Flat);
    let map = entity.map.as_ref().and_then(|name| scene.maps.get(name));
    // In 2d the depth keeps nothing apart.
    let (z, half_z) = if is_flat { (0.0, 1.0) } else { (z, half_z) };
    Some(Limits {
        low: [x - half_x, y - half_y, z - half_z],
        high: [x + half_x, y + half_y, z + half_z],
        is_fixed,
        pieces,
        grid: map.map(|map| {
            let ((columns, rows), [width, height, _]) = (map.size(), map.tile_size(entity.size));
            Grid {
                count: [columns as f32, rows as f32],
                tile: [width, height],
                is_turned: entity.rotation != [0.0; 3],
            }
        }),
    })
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

fn usual_step() -> f32 {
    0.3
}

fn usual_slope() -> f32 {
    50.0
}

fn yes() -> bool {
    true
}
