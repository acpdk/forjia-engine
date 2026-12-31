use std::sync::Arc;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::check_name;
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
