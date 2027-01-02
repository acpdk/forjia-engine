use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{MAX_COORDINATE, check_name};
use crate::{Diagnostic, Scene, Space};

/// Ground made of heights, such as a valley or a mountain.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Land {
    /// A grey PNG, best of 16 bits. Black is the bottom of the entity that shows it and white its top.
    /// The first row is at -z and the first column at -x.
    pub heights: String,
    /// A PNG with the colour of the ground from above, stretched over all of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<String>,
    /// What `heights` has, once somebody read it.
    #[serde(skip)]
    pub read: Option<Arc<Heights>>,
}

/// The heights of a [`Land`], in rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heights {
    /// How many there are in a row.
    pub columns: usize,
    /// From 0 at the bottom to 65535 at the top.
    pub values: Vec<u16>,
}

impl Heights {
    /// How many rows there are.
    pub fn rows(&self) -> usize {
        self.values.len().checked_div(self.columns).unwrap_or_default()
    }

    /// The height and the slopes along x and z at a place, all as shares of the box of the ground
    /// from its middle. Nothing outside of it.
    pub fn under(&self, x: f32, z: f32) -> Option<[f32; 3]> {
        let count = [self.columns, self.rows()].map(|it| it.saturating_sub(1));
        let [across, down] = [(x + 0.5) * count[0] as f32, (z + 0.5) * count[1] as f32];
        let is_inside = |at: f32, count: usize| at >= 0.0 && at < count as f32;
        if !is_inside(across, count[0]) || !is_inside(down, count[1]) {
            return None;
        }
        let (column, row) = (across as usize, down as usize);
        let (more, less) = (across.fract(), down.fract());
        let of = |right: usize, below: usize| {
            self.at(row.saturating_add(below), column.saturating_add(right))
        };
        // Each square is cut from its top right to its bottom left.
        let (corner, east, south) = if more + less <= 1.0 {
            (of(0, 0), of(1, 0) - of(0, 0), of(0, 1) - of(0, 0))
        } else {
            let (east, south) = (of(1, 1) - of(0, 1), of(1, 1) - of(1, 0));
            (of(1, 1) - east - south, east, south)
        };
        let height = corner + east * more + south * less;
        Some([height, east * count[0] as f32, south * count[1] as f32])
    }

    /// The height at a row and a column, from -0.5 to 0.5; the nearest one when there is none.
    pub fn at(&self, row: usize, column: usize) -> f32 {
        let row = row.min(self.rows().saturating_sub(1));
        let column = column.min(self.columns.saturating_sub(1));
        let place = row.saturating_mul(self.columns).saturating_add(column);
        self.values.get(place).map_or(0.0, |it| f32::from(*it) / 65_535.0 - 0.5)
    }
}

/// Many copies of a model that stand still, such as the trees of a forest.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Copies {
    /// A JSON file with a list for each copy: `[x, y, z, turn, size]`. The first three are the middle
    /// of its bottom, in metres from the entity that shows them; then the degrees that it is turned
    /// around y, and its size, where 1 is that of the entity.
    pub file: String,
    /// What `file` has, once somebody read it.
    #[serde(skip)]
    pub read: Option<Arc<Vec<[f32; 5]>>>,
}

/// Most lists of copies of a scene.
const MAX_LISTS: usize = 64;
/// Most copies of a scene.
pub(crate) const MAX_COPIES: usize = 200_000;
/// Smallest and largest size of a copy.
const COPY_SIZES: std::ops::RangeInclusive<f32> = 0.01..=100.0;

impl Scene {
    /// What is wrong in the lists of copies, once their files were read.
    pub fn check_places(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        let mut total = 0_usize;
        for (name, copies) in &self.copies {
            let path = format!("copies.{name}.file");
            let read = copies.read.iter().flat_map(|it| it.iter());
            let is_wrong = |[x, y, z, turn, size]: &[f32; 5]| {
                let is_near = [x, y, z].iter().all(|it| it.abs() <= MAX_COORDINATE);
                !is_near || !turn.is_finite() || !COPY_SIZES.contains(size)
            };
            if let Some(index) = read.clone().position(is_wrong) {
                found.push(Diagnostic::new(
                    "bad_copy",
                    &path,
                    format!("the copy {index}, counting from 0, is too far or has a wrong size"),
                    "Write `[x, y, z, turn, size]` in metres and degrees, with a size from 0.01 to 100.",
                ));
            }
            let shown = self.entities.iter().filter(|it| it.copies.as_ref() == Some(name));
            total = total.saturating_add(read.count().saturating_mul(shown.count()));
        }
        if total > MAX_COPIES {
            found.push(Diagnostic::new(
                "too_many_copies",
                "copies",
                format!("{total} copies, the limit is {MAX_COPIES}"),
                "Use fewer, or join several plants in one model.",
            ));
        }
        found
    }

    pub(crate) fn check_copies(&self, found: &mut Vec<Diagnostic>) {
        if self.copies.len() > MAX_LISTS {
            found.push(Diagnostic::new(
                "too_many_lists",
                "copies",
                format!("{} lists of copies, the limit is {MAX_LISTS}", self.copies.len()),
                "Join those of the same model.",
            ));
            return;
        }
        for name in self.copies.keys() {
            check_name("copies", name, found);
        }
    }

    pub(crate) fn check_copies_of_entities(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(copies) = &entity.copies else { continue };
            let path = format!("entities[{index}]");
            if !self.copies.contains_key(copies) {
                found.push(Diagnostic::new(
                    "unknown_copies",
                    format!("{path}.copies"),
                    format!("`copies` has no `{copies}`"),
                    "Add it to `copies` with its file, or use a name from there.",
                ));
            }
            if entity.model.is_none() {
                found.push(Diagnostic::new(
                    "copies_without_model",
                    format!("{path}.copies"),
                    "only a `model` can be in many places",
                    "Add `model`, or remove `copies`.",
                ));
            }
            let alone = [
                ("physics", entity.physics.is_some()),
                ("breaks", entity.breaks.is_some()),
                ("animation", entity.animation.is_some()),
            ];
            for (field, _) in alone.iter().filter(|(_, is_there)| *is_there) {
                found.push(Diagnostic::new(
                    "copies_that_do_more",
                    format!("{path}.{field}"),
                    format!("copies are only drawn, so `{field}` would do nothing"),
                    "Use an entity of its own for each thing that does more than being seen.",
                ));
            }
        }
    }
}

/// Most grounds of a scene.
pub(crate) const MAX_LANDS: usize = 16;

impl Scene {
    pub(crate) fn check_lands(&self, found: &mut Vec<Diagnostic>) {
        if self.lands.len() > MAX_LANDS {
            found.push(Diagnostic::new(
                "too_many_lands",
                "lands",
                format!("{} grounds, the limit is {MAX_LANDS}", self.lands.len()),
                "Join them: one ground may have thousands of heights along each side.",
            ));
            return;
        }
        for name in self.lands.keys() {
            check_name("lands", name, found);
        }
    }

    pub(crate) fn check_lands_of_entities(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(land) = &entity.land else { continue };
            let path = format!("entities[{index}]");
            if !self.lands.contains_key(land) {
                found.push(Diagnostic::new(
                    "unknown_land",
                    format!("{path}.land"),
                    format!("`lands` has no `{land}`"),
                    "Add it to `lands` with its heights, or use a name from there.",
                ));
            }
            if entity.rotation != [0.0; 3] {
                found.push(Diagnostic::new(
                    "turned_land",
                    format!("{path}.rotation"),
                    "the ground cannot be turned",
                    "Remove `rotation`, and turn the image of its heights instead.",
                ));
            }
            let coat = entity.material.as_ref().and_then(|coat| self.materials.get(&coat.name));
            if coat.is_some_and(|it| it.corners.is_some()) {
                found.push(Diagnostic::new(
                    "land_that_bends",
                    format!("{path}.material"),
                    "a material with `corners` cannot be on the ground, whose heights say where it is",
                    "Remove `corners` from the material, or change the heights.",
                ));
            }
            if self.physics.as_ref().is_some_and(|it| it.space == Space::Flat)
                && entity.physics.is_some()
            {
                found.push(Diagnostic::new(
                    "land_in_the_plane",
                    format!("{path}.physics"),
                    "in 2d nothing can walk on a ground of heights",
                    "Use `\"space\": \"3d\"`, or a tile `map`.",
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    fn scene(more: serde_json::Value) -> serde_json::Value {
        let mut scene = json!({
            "format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 5, 5], "target": [0, 0, 0],
                       "projection": {"kind": "perspective", "fov_degrees": 60}}});
        scene.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        scene
    }

    fn entity(id: &str, more: serde_json::Value) -> serde_json::Value {
        let mut entity =
            json!({"id": id, "position": [0, 0, 0], "size": [10, 2, 10], "color": [1, 1, 1]});
        entity.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        entity
    }

    #[test]
    fn says_what_is_wrong_with_copies() {
        let text = scene(json!({
            "models": {"tree": "tree.glb"},
            "copies": {"forest": {"file": "forest.json"}},
            "entities": [
                entity("good", json!({"model": "tree", "copies": "forest"})),
                entity("other", json!({"model": "tree", "copies": "wood"})),
                entity("bare", json!({"copies": "forest"})),
                entity("solid", json!({"model": "tree", "copies": "forest",
                    "physics": {"motion": "fixed"}})),
            ]
        }));
        let found = crate::parse_scene(&text.to_string()).unwrap_err();
        for wrong in ["entities[1].copies", "entities[2].copies", "entities[3].physics"] {
            assert!(found.iter().any(|it| it.path == wrong), "{wrong} is not in {found:?}");
        }
        assert!(!found.iter().any(|it| it.path.starts_with("entities[0]")), "{found:?}");

        let mut good = text;
        good["entities"].as_array_mut().unwrap().truncate(1);
        let mut good = crate::parse_scene(&good.to_string()).unwrap();
        let mut check = |copies: Vec<[f32; 5]>| {
            good.copies.get_mut("forest").unwrap().read = Some(std::sync::Arc::new(copies));
            good.check_places().iter().map(|it| it.code).collect::<Vec<_>>()
        };
        let one = [1.0, 2.0, 3.0, 90.0, 1.5];
        assert!(check(vec![one; super::MAX_COPIES]).is_empty());
        assert_eq!(check(vec![one; super::MAX_COPIES + 1]), ["too_many_copies"]);
        assert_eq!(check(vec![one, [1.0, 2.0, 3.0, 90.0, 0.0]]), ["bad_copy"]);
        assert_eq!(check(vec![[f32::NAN, 2.0, 3.0, 90.0, 1.0]]), ["bad_copy"]);
    }

    #[test]
    fn says_what_is_wrong_with_each_ground() {
        let scene = scene(json!({
            "physics": {"space": "2d"},
            "lands": {"hill": {"heights": "hill.png"}},
            "materials": {"m": {"file": "m.wgsl", "corners": {"reach": 0.1}}},
            "entities": [
                entity("good", json!({"land": "hill"})),
                entity("other", json!({"land": "valley"})),
                entity("turned", json!({"land": "hill", "rotation": [0, 45, 0]})),
                entity("bent", json!({"land": "hill", "material": {"name": "m"}})),
                entity("flat", json!({"land": "hill", "physics": {"motion": "fixed"}})),
            ]
        }));
        let found = crate::parse_scene(&scene.to_string()).unwrap_err();
        let found: Vec<_> = found.iter().map(|it| (it.code, it.path.as_str())).collect();
        let expected = [
            ("unknown_land", "entities[1].land"),
            ("turned_land", "entities[2].rotation"),
            ("land_that_bends", "entities[3].material"),
            ("land_in_the_plane", "entities[4].physics"),
        ];
        for wrong in expected {
            assert!(found.contains(&wrong), "{wrong:?} is not in {found:?}");
        }
        assert!(!found.iter().any(|(_, path)| path.starts_with("entities[0]")), "{found:?}");
    }
}
