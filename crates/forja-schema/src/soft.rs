use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{MAX_ENTITIES, check_name};
use crate::{Diagnostic, Entity, Scene};

/// Most entities with cloth or hair in a scene. Each one costs time in every tick.
pub const MAX_SOFT: usize = 16;
/// Fastest wind, in metres per second.
const MAX_WIND: f32 = 60.0;

/// Air that moves, for cloth, hair and the effects with `wind`. Nothing stops it, and the smoke
/// that fills rooms does not follow it.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wind {
    /// Where it goes; its length does not matter.
    pub direction: [f32; 3],
    /// Metres per second: 2 is a breeze, 8 holds a flag up and 20 is a storm.
    #[schemars(range(min = 0, max = MAX_WIND))]
    pub speed: f32,
    /// How much it changes from one moment and place to another, from 0 to 1. Without gusts a flag
    /// hardly moves.
    #[serde(default = "half")]
    #[schemars(range(min = 0, max = 1))]
    pub gusts: f32,
}

/// Who wears an entity with cloth or hair.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Worn {
    /// Id of the entity that it moves and turns with, always in the place that it has beside it at
    /// the start.
    pub by: String,
    /// Bone of the model of that entity that also moves it in the picture, such as `head`. Place it
    /// on the model at rest. `check` lists the bones of each model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bone: Option<String>,
}

fn half() -> f32 {
    0.5
}

impl Wind {
    pub(crate) fn validate(&self, found: &mut Vec<Diagnostic>) {
        let length: f64 = self.direction.iter().map(|it| f64::from(*it) * f64::from(*it)).sum();
        for (field, is_right, problem) in [
            ("direction", length > 0.0 && length.is_finite(), "it has no length"),
            ("speed", (0.0..=MAX_WIND).contains(&self.speed), "it is outside 0 to 60"),
            ("gusts", (0.0..=1.0).contains(&self.gusts), "it is outside 0 to 1"),
        ] {
            if !is_right {
                found.push(Diagnostic::new(
                    "bad_wind",
                    format!("wind.{field}"),
                    problem,
                    "Start with {\"direction\": [1, 0, 0], \"speed\": 5}.",
                ));
            }
        }
    }
}

impl Scene {
    /// Checks the cloth and hair of the entities and who wears them.
    pub(crate) fn check_soft(&self, found: &mut Vec<Diagnostic>) {
        let entities = || self.entities.iter().take(MAX_ENTITIES);
        let by_id: BTreeMap<&str, &Entity> = entities().map(|it| (it.id.as_str(), it)).collect();
        let mut count = 0_usize;
        for (index, entity) in entities().enumerate() {
            let path = format!("entities[{index}]");
            let is_soft = entity.is_soft();
            count = count.saturating_add(usize::from(is_soft));
            if let Some(cloth) = &entity.cloth {
                cloth.validate(&path, entity.size, found);
            }
            if let Some(hair) = &entity.hair {
                hair.validate(&path, entity.size, found);
            }
            if entity.cloth.is_some() && entity.hair.is_some() {
                found.push(Diagnostic::new(
                    "cloth_and_hair",
                    format!("{path}.hair"),
                    "the entity already has `cloth`",
                    "Give each one its own entity.",
                ));
            }
            if let Some(worn) = &entity.worn {
                let problem = if !is_soft {
                    Some("only cloth and hair are worn")
                } else if entity.physics.is_some() {
                    Some("the physics already move it")
                } else {
                    let wearer = by_id.get(worn.by.as_str()).filter(|it| it.id != entity.id);
                    wearer_problem(worn, wearer.copied())
                };
                if let Some(problem) = problem {
                    found.push(Diagnostic::new(
                        "bad_worn",
                        format!("{path}.worn"),
                        problem,
                        "Use {\"by\": ID, \"bone\": NAME} in the cloth or hair of another entity.",
                    ));
                }
                if let Some(bone) = &worn.bone {
                    check_name(&format!("{path}.worn.bone"), bone, found);
                }
            }
        }
        if count > MAX_SOFT {
            found.push(Diagnostic::new(
                "too_much_cloth",
                "entities",
                format!("{count} entities with cloth or hair, the limit is {MAX_SOFT}"),
                "Keep those that the player sees from near.",
            ));
        }
    }
}

impl Entity {
    pub(crate) fn is_soft(&self) -> bool {
        self.cloth.is_some() || self.hair.is_some()
    }
}

fn wearer_problem(worn: &Worn, wearer: Option<&Entity>) -> Option<&'static str> {
    let Some(wearer) = wearer else { return Some("no other entity has the id of `by`") };
    if wearer.worn.is_some() {
        Some("`by` is itself worn by another")
    } else if worn.bone.is_some() && wearer.model.is_none() {
        Some("`by` has no model, so it has no bones")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{InputLog, parse_scene};

    fn scene() -> Value {
        json!({
            "format": 2, "seed": 1, "background": [0, 0, 0],
            "wind": {"direction": [1, 0, 0], "speed": 5},
            "camera": {"position": [0, 0, 9], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 1}},
            "models": {"person": "person.glb"},
            "entities": [
                {"id": "hero", "position": [0, 1, 0], "size": [1, 2, 1], "color": [1, 1, 1],
                 "model": "person"},
                {"id": "cape", "position": [0, 1, 0], "size": [1, 1, 1], "color": [1, 0, 0],
                 "cloth": {}, "worn": {"by": "hero", "bone": "chest"}},
                {"id": "wig", "position": [0, 2, 0], "size": [0.2, 0.2, 0.2], "color": [0, 0, 0],
                 "hair": {"length": 0.3}, "worn": {"by": "hero"}}
            ]
        })
    }

    fn codes(scene: &Value) -> Vec<(&'static str, String)> {
        let found = parse_scene(&scene.to_string()).unwrap_err();
        found.into_iter().map(|it| (it.code, it.path)).collect()
    }

    #[test]
    fn reads_cloth_and_hair_with_what_they_have_by_default() {
        let read = parse_scene(&scene().to_string()).unwrap();
        assert_eq!(read.wind.as_ref().unwrap().gusts, 0.5);
        assert_eq!(read.entities[1].cloth, Some(crate::Cloth::default()));
        assert_eq!(read.entities[2].hair.as_ref().unwrap().strands, 20_000);
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);
    }

    #[test]
    fn says_where_each_mistake_of_cloth_hair_and_wind_is() {
        let lock =
            |tied: f32| json!({"root": [0, 1, 0], "points": [[0, 1, 0]], "pinned_fraction": tied});
        let cases = [
            ("/wind/direction", json!([0, 0, 0]), "bad_wind", "wind.direction"),
            ("/wind/speed", json!(61), "bad_wind", "wind.speed"),
            (
                "/entities/1/cloth",
                json!({"stiffness": 2}),
                "bad_cloth",
                "entities[1].cloth.stiffness",
            ),
            (
                "/entities/1/cloth",
                json!({"held": "left", "fullness": 2}),
                "bad_cloth",
                "entities[1].cloth.fullness",
            ),
            ("/entities/1/size", json!([0.01, 1, 1]), "bad_cloth", "entities[1].size"),
            ("/entities/2/hair", json!({"length": 3}), "bad_hair", "entities[2].hair.length"),
            (
                "/entities/2/hair",
                json!({"length": 1, "strands": 1}),
                "bad_hair",
                "entities[2].hair.strands",
            ),
            (
                "/entities/2/hair",
                json!({"length": 1, "curl": -1}),
                "bad_hair",
                "entities[2].hair.curl",
            ),
            (
                "/entities/2/hair",
                json!({"length": 1, "tip_color": [2, 0, 0]}),
                "bad_color",
                "entities[2].hair.tip_color",
            ),
            (
                "/entities/2/hair",
                json!({"length": 1, "guides": [lock(1.0), lock(1.5)]}),
                "bad_hair",
                "entities[2].hair.guides[1]",
            ),
            ("/entities/2/size", json!([11, 1, 1]), "bad_hair", "entities[2].size"),
            ("/entities/1/worn/by", json!("nobody"), "bad_worn", "entities[1].worn"),
            ("/entities/1/worn/by", json!("cape"), "bad_worn", "entities[1].worn"),
            ("/entities/1/worn/by", json!("wig"), "bad_worn", "entities[1].worn"),
            ("/entities/1/worn/bone", json!("The Chest"), "bad_name", "entities[1].worn.bone"),
        ];
        for (pointer, value, code, path) in cases {
            let mut scene = scene();
            *scene.pointer_mut(pointer).unwrap() = value;
            assert_eq!(codes(&scene), [(code, path.to_string())], "{pointer}");
        }
        let mut both = scene();
        both["entities"][1]["hair"] = json!({"length": 1});
        assert_eq!(codes(&both), [("cloth_and_hair", "entities[1].hair".to_string())]);
        let mut hard = scene();
        hard["entities"][2]["hair"] = Value::Null;
        assert_eq!(codes(&hard), [("bad_worn", "entities[2].worn".to_string())]);
        let mut no_bones = scene();
        no_bones["entities"][0].as_object_mut().unwrap().remove("model");
        assert_eq!(codes(&no_bones), [("bad_worn", "entities[1].worn".to_string())]);
    }

    #[test]
    fn cloth_and_hair_have_a_limit_and_count_as_work() {
        let mut many = scene();
        let wig = many["entities"][2].clone();
        let wigs = |count: usize| {
            let wig = |index| {
                let mut wig = wig.clone();
                wig["id"] = json!(format!("wig_{index}"));
                wig.as_object_mut().unwrap().remove("worn");
                wig
            };
            (0..count).map(wig).collect::<Vec<_>>()
        };
        many["entities"] = json!(wigs(MAX_SOFT + 1));
        assert_eq!(codes(&many), [("too_much_cloth", "entities".to_string())]);
        many["entities"] = json!(wigs(MAX_SOFT));
        let scene = parse_scene(&many.to_string()).unwrap();
        let log = |ticks| InputLog { format: 1, ticks, players: None, spans: Vec::new() };
        assert!(log(6_000).check_work(&scene).is_none());
        assert_eq!(log(7_000).check_work(&scene).unwrap().code, "too_much_work");
    }
}
