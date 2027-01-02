use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::check_name;
use crate::{Diagnostic, Scene, unique_names};

/// Most substances of a scene.
pub const MAX_SUBSTANCES: usize = 32;
/// Most cells of a pool.
pub const MAX_POOL_CELLS: f32 = 65_536.0;
/// Smallest and largest side of a cell, in metres.
const CELL: [f32; 2] = [0.02, 2.0];
/// Fewest cells of a side of a pool.
const LEAST_CELLS: f32 = 4.0;
/// Most cells of a side of a pool.
const MOST_CELLS: f32 = 2048.0;
/// Most `fill` of a pool.
const MAX_FILLS: usize = 256;

/// Something that flows or piles up in a [`Pool`], such as water, oil, mud, lava, sand or snow. Four
/// numbers say how it moves and the rest how it looks; there are no kinds to choose from. What is
/// lighter floats on what is heavier, and so do the entities with `physics`, by their `density`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Substance {
    /// Kilograms in each square metre, as the `density` of entities in 2D: 1000 is water, 900 oil,
    /// 1600 sand, 2700 lava.
    #[schemars(range(min = 50, max = 20_000))]
    pub density: f32,
    /// How steep it piles up: height of a slope that holds, divided by its width. 0 flows flat, as
    /// every liquid; 0.6 is dry sand and 1 gravel.
    #[serde(default)]
    #[schemars(range(min = 0, max = 3))]
    pub friction: f32,
    /// How much of its own weight it holds without a slope, in pascals: 0 is dry sand, 300 mud, 1500
    /// wet sand and 20000 a soft rock.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1_000_000))]
    pub cohesion: f32,
    /// How thick it is, in pascal seconds: 0 is water, 10 oil, 500 honey seen from close, 3000 lava.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1_000_000))]
    pub viscosity: f32,
    /// Its colour, linear RGB; for something clear, where it is deep.
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: [f32; 3],
    /// Metres of it through which things are still seen. 0 hides everything.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1_000))]
    pub clarity: f32,
    /// How much its grains differ from each other, from 0, which is smooth, to 1.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub grain: f32,
    /// How much its surface shines, from 0 to 1.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub shine: f32,
    /// How much light it gives, as times its colour. More than 1 glows with the `glow` of `look`.
    #[serde(default)]
    #[schemars(range(min = 0, max = 100))]
    pub light: f32,
    /// How much foam it has where it is fast, from 0 to 1.
    #[serde(default)]
    #[schemars(range(min = 0, max = 1))]
    pub foam: f32,
    /// What it turns into when it touches another substance: `{"water": "stone"}` in lava.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub turns_into: BTreeMap<String, String>,
}

/// A box in which substances move, across x and y. It needs `physics` with 2D in the scene. The tiles
/// of maps and the entities with `physics` stop them, and they push the entities that move. What
/// leaves the box is gone.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pool {
    /// Metres of the side of a cell. Nothing thinner than it is told apart, and half as much takes
    /// four times as long: 0.1 for a level 16 metres wide.
    #[serde(default = "tenth")]
    #[schemars(range(min = 0.02, max = 2))]
    pub cell: f32,
    /// What it has at the start.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_FILLS))]
    pub fill: Vec<Fill>,
}

/// A rectangle full of a substance.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fill {
    /// Its name in `substances`.
    pub substance: String,
    /// Its middle, x and y of the level in metres.
    pub position: [f32; 2],
    /// Its width and height, in metres.
    pub size: [f32; 2],
}

fn tenth() -> f32 {
    0.1
}

impl Substance {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let numbers = [
            ("density", self.density, 50.0, 20_000.0),
            ("friction", self.friction, 0.0, 3.0),
            ("cohesion", self.cohesion, 0.0, 1_000_000.0),
            ("viscosity", self.viscosity, 0.0, 1_000_000.0),
            ("clarity", self.clarity, 0.0, 1_000.0),
            ("grain", self.grain, 0.0, 1.0),
            ("shine", self.shine, 0.0, 1.0),
            ("light", self.light, 0.0, 100.0),
            ("foam", self.foam, 0.0, 1.0),
            ("color[0]", self.color[0], 0.0, 1.0),
            ("color[1]", self.color[1], 0.0, 1.0),
            ("color[2]", self.color[2], 0.0, 1.0),
        ];
        for (field, number, least, most) in numbers {
            if !(least..=most).contains(&number) {
                found.push(Diagnostic::new(
                    "bad_substance",
                    format!("{path}.{field}"),
                    format!("it must be {least} to {most}"),
                    "The command `schema scene` describes each field of a substance.",
                ));
            }
        }
    }
}

fn unknown(path: String, name: &str) -> Diagnostic {
    Diagnostic::new(
        "unknown_substance",
        path,
        format!("`substances` has no `{name}`"),
        "Add it to `substances`, or use a name from there.",
    )
}

impl Scene {
    /// Checks the substances.
    pub(crate) fn check_pools(&self, found: &mut Vec<Diagnostic>) {
        if self.substances.len() > MAX_SUBSTANCES {
            found.push(Diagnostic::new(
                "too_many_substances",
                "substances",
                format!("{} substances, the limit is {MAX_SUBSTANCES}", self.substances.len()),
                "Keep only the ones this level uses.",
            ));
            return;
        }
        for (name, substance) in &self.substances {
            check_name("substances", name, found);
            let path = format!("substances.{name}");
            substance.validate(&path, found);
            for name in substance.turns_into.iter().flat_map(|(one, other)| [one, other]) {
                if !self.substances.contains_key(name) {
                    found.push(unknown(format!("{path}.turns_into"), name));
                }
            }
        }
    }

    pub(crate) fn check_pools_of_entities(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(pool) = &entity.pool else { continue };
            let path = format!("entities[{index}].pool");
            let is_flat = self.physics.as_ref().is_some_and(|it| it.space == crate::Space::Flat);
            if !is_flat {
                found.push(Diagnostic::new(
                    "pool_without_physics",
                    &path,
                    "the scene has no `physics` in 2D",
                    "Add `physics` in 2D to the scene; for still water in 3D use `water`.",
                ));
            }
            let [width, height, _] = entity.size;
            let cells = [width / pool.cell, height / pool.cell];
            let is_right = (CELL[0]..=CELL[1]).contains(&pool.cell)
                && cells.iter().all(|it| (LEAST_CELLS..=MOST_CELLS).contains(it))
                && cells[0] * cells[1] <= MAX_POOL_CELLS;
            if !is_right {
                found.push(Diagnostic::new(
                    "bad_pool",
                    format!("{path}.cell"),
                    format!(
                        "`size` divided by it must give {LEAST_CELLS} to {MOST_CELLS} cells for each side and \
                         {MAX_POOL_CELLS} in all, and it must be {} to {} metres",
                        CELL[0], CELL[1]
                    ),
                    "Use a larger cell or a smaller `size`.",
                ));
            }
            for (place, fill) in pool.fill.iter().enumerate() {
                if !self.substances.contains_key(&fill.substance) {
                    found.push(unknown(format!("{path}.fill[{place}].substance"), &fill.substance));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::parse_scene;

    fn scene() -> Value {
        json!({"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 9], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 6}},
            "physics": {"space": "2d"},
            "substances": {
                "lava": {"density": 2700, "color": [1, 0.2, 0], "turns_into": {"water": "stone"}},
                "stone": {"density": 2500, "color": [0.1, 0.1, 0.1]},
                "water": {"density": 1000, "color": [0, 0.1, 0.2]}},
            "entities": [{"id": "pool", "position": [0, 0, 0], "size": [8, 6, 1],
                "color": [1, 1, 1], "pool": {"fill": [
                    {"substance": "water", "position": [0, -1], "size": [8, 2]}]}}]})
    }

    fn codes(change: impl Fn(&mut Value)) -> Vec<(String, String)> {
        let mut scene = scene();
        change(&mut scene);
        let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
        found.into_iter().map(|it| (it.code.to_string(), it.path)).collect()
    }

    #[test]
    fn says_where_each_mistake_of_a_pool_or_a_substance_is() {
        assert_eq!(codes(|_| {}), []);
        type Change = fn(&mut Value);
        let cases: [(Change, &str, &str); 8] = [
            (
                |it| it["physics"] = json!({"space": "3d"}),
                "pool_without_physics",
                "entities[0].pool",
            ),
            (
                |it| it["entities"][0]["pool"]["cell"] = json!(0.02),
                "bad_pool",
                "entities[0].pool.cell",
            ),
            (
                |it| it["entities"][0]["pool"]["cell"] = json!(2),
                "bad_pool",
                "entities[0].pool.cell",
            ),
            (
                |it| it["entities"][0]["size"] = json!([300, 1, 1]),
                "bad_pool",
                "entities[0].pool.cell",
            ),
            (
                |it| it["entities"][0]["pool"]["fill"][0]["substance"] = json!("wine"),
                "unknown_substance",
                "entities[0].pool.fill[0].substance",
            ),
            (
                |it| it["substances"]["lava"]["turns_into"] = json!({"water": "glass"}),
                "unknown_substance",
                "substances.lava.turns_into",
            ),
            (|it| it["substances"]["water"]["density"] = json!(1), "", "substances.water.density"),
            (
                |it| it["substances"]["water"]["color"][1] = json!(2),
                "",
                "substances.water.color[1]",
            ),
        ];
        for (change, code, path) in cases {
            let found = codes(change);
            assert_eq!(found.len(), 1, "{path}: {found:?}");
            assert_eq!(found[0].1, path);
            assert!(code.is_empty() || found[0].0 == code, "{found:?}");
        }
    }

    #[test]
    fn a_scene_has_a_limit_of_substances() {
        let many = |it: &mut Value| {
            for index in 0..super::MAX_SUBSTANCES {
                it["substances"][format!("more_{index}")] =
                    json!({"density": 1000, "color": [0, 0, 0]});
            }
        };
        assert_eq!(codes(many)[0].0, "too_many_substances");
    }
}
