//! What is missing in a scene for the shadows of a flat level.

use forja_schema::{Entity, Scene};

/// Why the lamps with `flat_shadows` and the entities with `blocks_light` of a scene change nothing.
pub(crate) fn lost_shadows(scene: &Scene) -> Option<String> {
    let lamp = scene.entities.iter().find(|it| it.lamp.as_ref().is_some_and(|it| it.flat_shadows));
    let blocker = scene.entities.iter().find(|it| it.blocks_light);
    match (lamp, blocker) {
        (None, None) => None,
        (Some(lamp), None) => Some(format!(
            "`{}`: its lamp has `flat_shadows`, but nothing stops its light; `\"blocks_light\": true` in \
             the entities of the walls and the characters solves it",
            lamp.id
        )),
        (None, Some(blocker)) => Some(format!(
            "`{}`: it has `blocks_light`, but no lamp has `flat_shadows`, so it casts no shadow; \
             `\"flat_shadows\": true` in a `lamp` solves it",
            blocker.id
        )),
        (Some(lamp), Some(_)) if scene.look.as_ref().is_some_and(|it| it.bounced_light) => {
            Some(format!(
                "`{}`: `bounced_light` in the `look` takes away the shadows of its `flat_shadows`; use \
                 only one of them",
                lamp.id
            ))
        }
        (Some(lamp), Some(_)) => {
            let is_seen = scene.entities.iter().any(|it| receives_light(scene, it));
            (!is_seen).then(|| {
                format!(
                    "`{}`: its shadows are not seen, because no sheet receives light; `\"lit\": true`, \
                     a `volume` or a `relief` in the sheets of the background and the walls solves it",
                    lamp.id
                )
            })
        }
    }
}

fn receives_light(scene: &Scene, entity: &Entity) -> bool {
    let sheet = match (&entity.sprite, &entity.map) {
        (Some(sprite), _) => &sprite.sheet,
        (None, Some(map)) => match scene.maps.get(map) {
            Some(map) => &map.sheet,
            None => return false,
        },
        // A lamp, a room or an emitter without a drawing is not seen.
        (None, None) => {
            let is_hidden = entity.lamp.is_some() || entity.room || entity.emitter.is_some();
            return entity.model.is_some() || !is_hidden;
        }
    };
    scene.sheets.get(sheet).is_some_and(|it| it.lit || it.volume > 0.0 || it.relief.is_some())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn warning(change: impl Fn(&mut Value)) -> Option<String> {
        let mut scene = json!({
            "format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 9], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 9}},
            "sheets": {"rock": {"image": "a.png", "cell": [8, 8], "lit": true,
                                "animations": {"still": {"cells": [0]}}}},
            "entities": [
                {"id": "torch", "position": [0, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1],
                 "lamp": {"color": [1, 1, 1], "reach": 8, "flat_shadows": true}},
                {"id": "wall", "position": [2, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1],
                 "sprite": {"sheet": "rock", "animation": "still"}, "blocks_light": true}
            ]
        });
        change(&mut scene);
        lost_shadows(&forja_schema::parse_scene(&scene.to_string()).unwrap())
    }

    #[test]
    fn says_why_the_shadows_of_a_flat_level_are_not_seen() {
        assert_eq!(warning(|_| {}), None);
        let nothing_stops = warning(|it| it["entities"][1]["blocks_light"] = json!(false));
        assert!(
            nothing_stops.unwrap().contains("`torch`: its lamp has `flat_shadows`, but nothing")
        );
        let no_lamp = warning(|it| it["entities"][0]["lamp"]["flat_shadows"] = json!(false));
        assert!(no_lamp.unwrap().contains("`wall`: it has `blocks_light`, but no lamp"));
        let not_lit = warning(|it| it["sheets"]["rock"]["lit"] = json!(false));
        assert!(not_lit.unwrap().contains("no sheet receives light"));
        let swollen = warning(|it| {
            it["sheets"]["rock"]["lit"] = json!(false);
            it["sheets"]["rock"]["volume"] = json!(1);
        });
        assert_eq!(swollen, None);
        let bounces = warning(|it| it["look"] = json!({"bounced_light": true}));
        assert!(bounces.unwrap().contains("`bounced_light` in the `look` takes away"));
        let on_a_shape = warning(|it| {
            it["sheets"]["rock"]["lit"] = json!(false);
            it["entities"].as_array_mut().unwrap().push(
                json!({"id": "floor", "position": [0, 0, -1], "size": [9, 9, 1], "color": [1, 1, 1]}),
            );
        });
        assert_eq!(on_a_shape, None);
    }
}
