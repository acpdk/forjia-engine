use serde::de::DeserializeOwned;

use crate::diagnostic::limit;
use crate::scene::check_scene_format;
use crate::{Bindings, Controls, Diagnostic, InputLog, Promises, Scene, Sounds};

/// Largest file the engine reads, in bytes.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Reads and validates a scene.
///
/// # Errors
/// The first [`MAX_DIAGNOSTICS`](crate::MAX_DIAGNOSTICS) mistakes, or only the first one when the
/// text does not have the shape of a scene.
pub fn parse_scene(text: &str) -> Result<Scene, Vec<Diagnostic>> {
    let scene: Scene =
        parse(text, &as_in_schema("scene")).map_err(|found| with_old_format(text, found))?;
    fail_on_any(scene.validate()).map(|()| scene)
}

/// Reads the file of a region of `scene` called `name`, and puts what it has in it.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_region(text: &str, name: &str, scene: &mut Scene) -> Result<(), Vec<Diagnostic>> {
    let region = parse(text, &as_in_schema("region"))?;
    scene.add_region(name, region).map_err(|mut found| {
        limit(&mut found);
        found
    })
}

/// Reads an input log and validates it against the controls the game understands.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_input_log(text: &str, controls: &Controls) -> Result<InputLog, Vec<Diagnostic>> {
    let log: InputLog = parse(text, &as_in_schema("input"))?;
    fail_on_any(log.validate(controls)).map(|()| log)
}

/// Reads control bindings and validates them against the controls the game understands.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_bindings(text: &str, controls: &Controls) -> Result<Bindings, Vec<Diagnostic>> {
    let bindings: Bindings = parse(text, &as_in_schema("bindings"))?;
    fail_on_any(bindings.validate(controls)).map(|()| bindings)
}

/// Reads the sounds of a game. It does not open the audio files.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_sounds(text: &str) -> Result<Sounds, Vec<Diagnostic>> {
    let sounds: Sounds = parse(text, &as_in_schema("sounds"))?;
    fail_on_any(sounds.validate()).map(|()| sounds)
}

/// Reads what a game promises in every tick.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_promises(text: &str) -> Result<Promises, Vec<Diagnostic>> {
    let promises: Promises = parse(text, &as_in_schema("promises"))?;
    fail_on_any(promises.validate()).map(|()| promises)
}

/// Reads a saved game, whose contents only `forja-core` and the rules know.
///
/// # Errors
/// The first mistake.
pub fn parse_save<T: DeserializeOwned>(text: &str) -> Result<T, Vec<Diagnostic>> {
    parse(
        text,
        "Save the game again: the rules or the engine changed since, or the file is damaged.",
    )
}

/// Puts first what a scene of an older format has to change: a field that went away is also a mistake
/// in its shape, which alone does not say why.
fn with_old_format(text: &str, mut found: Vec<Diagnostic>) -> Vec<Diagnostic> {
    #[derive(serde::Deserialize)]
    struct Head {
        format: u32,
        // Other files also say format 1, and only a scene has this.
        #[serde(rename = "entities")]
        _entities: serde::de::IgnoredAny,
    }
    if let Ok(Head { format: 1, .. }) = serde_json::from_str(text) {
        let mut all = Vec::new();
        check_scene_format(1, &mut all);
        all.append(&mut found);
        return all;
    }
    found
}

fn fail_on_any(mut found: Vec<Diagnostic>) -> Result<(), Vec<Diagnostic>> {
    limit(&mut found);
    if found.is_empty() { Ok(()) } else { Err(found) }
}

fn as_in_schema(format: &str) -> String {
    format!("Compare it with the output of the `schema {format}` command.")
}

fn parse<T: DeserializeOwned>(text: &str, fix: &str) -> Result<T, Vec<Diagnostic>> {
    let mut json = serde_json::Deserializer::from_str(text);
    let value = serde_path_to_error::deserialize(&mut json).map_err(|error| {
        let path = error.path().to_string();
        vec![bad_shape(path, error.inner(), fix)]
    })?;
    json.end().map_err(|error| vec![bad_shape(".".into(), &error, fix)])?;
    Ok(value)
}

fn bad_shape(path: String, error: &serde_json::Error, fix: &str) -> Diagnostic {
    Diagnostic::new("bad_shape", path, error.to_string(), fix)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{
        AutoExposure, EntityPhysics, InputSpan, Look, MAX_CONTROLS, MAX_DIAGNOSTICS, MAX_ENTITIES,
        MAX_MODELS, MAX_PIECES, MAX_SCENE_PIECES, MAX_SHEETS, MAX_SPANS, MAX_TICKS,
        MAX_TOUCH_AREAS, Motion, Shape,
    };
    use serde_json::{Value, json};

    fn scene() -> Value {
        json!({
            "format": 2, "seed": 7, "background": [0, 0, 0],
            "camera": {"position": [0, 5, 5], "target": [0, 0, 0],
                       "projection": {"kind": "perspective", "fov_degrees": 60}},
            "entities": [{"id": "a", "tags": [], "position": [0, 0, 0],
                          "rotation": [0, 0, 0], "shape": "box", "size": [1, 1, 1], "color": [1, 0, 0]}]
        })
    }

    fn codes(pointer: &str, value: Value) -> Vec<(&'static str, String)> {
        let mut scene = scene();
        *scene.pointer_mut(pointer).unwrap() = value;
        let found = parse_scene(&scene.to_string()).unwrap_err();
        found.into_iter().map(|d| (d.code, d.path)).collect()
    }

    #[test]
    fn reads_a_valid_scene() {
        assert_eq!(parse_scene(&scene().to_string()).unwrap().entities.len(), 1);
    }

    #[test]
    fn a_scene_of_the_first_format_with_a_field_that_went_away_says_what_to_do() {
        for field in ["resolution", "steady", "many_lamps", "skip_hidden", "drawn"] {
            let mut old = scene();
            old["look"] = json!({ field: 1 });
            let one = |old: &Value| parse_scene(&old.to_string()).unwrap_err();
            assert_eq!(one(&old).len(), 1, "{field}");
            assert_eq!(one(&old)[0].code, "bad_shape", "{field}");
            old["format"] = json!(1);
            let found = one(&old);
            assert_eq!((found[0].code, found[1].code), ("unknown_format", "bad_shape"), "{field}");
            assert!(found[0].fix.contains(field), "{field}: {}", found[0].fix);
        }
        let other = parse_scene(r#"{"format": 1, "ticks": 9, "spans": []}"#).unwrap_err();
        assert_eq!((other.len(), other[0].code), (1, "bad_shape"));
    }

    #[test]
    fn says_where_each_mistake_is() {
        let cases = [
            ("/format", json!(1), "unknown_format", "format"),
            ("/seed", json!("x"), "bad_shape", "seed"),
            ("/background", json!([0, 0, 255]), "bad_color", "background"),
            ("/camera/position", json!([0, 9, 0]), "vertical_camera", "camera.target"),
            ("/camera/position", json!([0, 2000, 1]), "bad_camera_distance", "camera.target"),
            (
                "/camera/projection/fov_degrees",
                json!(171),
                "bad_fov",
                "camera.projection.fov_degrees",
            ),
            (
                "/camera/projection",
                json!({"kind": "orthographic", "height": 0}),
                "bad_height",
                "camera.projection.height",
            ),
            ("/camera/target", json!([0, 5, 5]), "bad_camera_distance", "camera.target"),
            ("/entities/0/tags", json!(["Big"]), "bad_name", "entities[0].tags"),
            ("/entities/0/size", json!([1, 1, 1e6]), "bad_size", "entities[0].size"),
            ("/entities/0/id", json!("Big Coin"), "bad_name", "entities[0].id"),
            ("/entities/0/id", json!("a".repeat(65)), "bad_name", "entities[0].id"),
            ("/entities/0/position", json!([1e30, 0, 0]), "out_of_range", "entities[0].position"),
            ("/entities/0/position", json!([1e300, 0, 0]), "bad_shape", "entities[0].position[0]"),
            ("/entities/0/size", json!([1, 0, 1]), "bad_size", "entities[0].size"),
            ("/entities/0/rotation", json!([0, 361, 0]), "bad_rotation", "entities[0].rotation"),
            ("/entities/0/shape", json!("cone"), "bad_shape", "entities[0].shape"),
            ("/entities/0/shape", json!({"ball": null}), "bad_shape", "entities[0].shape"),
            ("/entities/0/size", json!([1, 1]), "bad_shape", "entities[0].size"),
        ];
        for (pointer, value, code, path) in cases {
            assert_eq!(codes(pointer, value), [(code, path.to_string())], "{pointer}");
        }
    }

    #[test]
    fn says_where_each_mistake_of_the_screen_is() {
        let codes = |screen: Value, pixels: Option<Value>| {
            let mut scene = scene();
            scene["screen"] = screen;
            if let Some(pixels) = pixels {
                scene["pixels"] = pixels;
            }
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.into_iter().map(|it| (it.code, it.path)).collect::<Vec<_>>()
        };
        let good = json!({"narrowest": [4, 3], "widest": [16, 9]});
        assert_eq!(codes(good.clone(), None), []);
        assert_eq!(codes(json!({"narrowest": [16, 9], "widest": [32, 18]}), None), []);
        for (screen, pixels, code, path) in [
            (
                json!({"narrowest": [0, 3], "widest": [16, 9]}),
                None,
                "bad_screen_shape",
                "screen.narrowest",
            ),
            (
                json!({"narrowest": [4, 3], "widest": [16, 10_001]}),
                None,
                "bad_screen_shape",
                "screen.widest",
            ),
            (
                json!({"narrowest": [16, 9], "widest": [4, 3]}),
                None,
                "crossed_screen_shapes",
                "screen",
            ),
            (good, Some(json!({"width": 320, "height": 180})), "screen_with_pixels", "screen"),
        ] {
            assert_eq!(codes(screen, pixels), [(code, path.to_string())]);
        }
    }

    #[test]
    fn says_where_each_mistake_of_a_sprite_or_a_map_is() {
        let mut good = scene();
        good["pixels"] = json!({"width": 320, "height": 180, "palette": ["#000000", "#ffFFff"]});
        good["sheets"] = json!({"a": {"image": "a.png", "relief": null, "volume": 1, "cell": [8, 8],
            "animations": {"still": {"cells": [0]}, "walk": {"cells": [1, 2], "ticks": 9}}}});
        good["maps"] = json!({"m": {"sheet": "a", "legend": {"#": "still"}, "rows": ["#. ", ".##"], "platforms": "#", "rim": {"color": [0.5, 0.4, 0.3], "width": 0.1}}});
        good["entities"][0]["sprite"] = json!({"sheet": "a", "animation": "walk"});
        let read = parse_scene(&good.to_string()).unwrap();
        assert_eq!(read.sheets["a"].animations["still"].ticks, 1);
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);

        let entity = "entities[0]";
        let cases = [
            ("/pixels/width", json!(8), "bad_picture_size", "pixels.width"),
            ("/pixels/height", json!(5000), "bad_picture_size", "pixels.height"),
            ("/pixels/palette/1", json!("red"), "bad_palette_color", "pixels.palette[1]"),
            ("/pixels/palette", json!(vec!["#000000"; 257]), "too_many_colors", "pixels.palette"),
            ("/sheets/a/cell", json!([0, 8]), "bad_cell", "sheets.a.cell"),
            ("/sheets/a/volume", json!(5), "bad_volume", "sheets.a.volume"),
            ("/sheets/a/relief", json!("b.png"), "two_reliefs", "sheets.a.volume"),
            (
                "/sheets/a/animations/walk/cells",
                json!([]),
                "bad_animation",
                "sheets.a.animations.walk.cells",
            ),
            (
                "/sheets/a/animations/walk/ticks",
                json!(0),
                "bad_animation",
                "sheets.a.animations.walk.ticks",
            ),
            ("/maps/m/sheet", json!("b"), "unknown_sheet", "maps.m.sheet"),
            ("/maps/m/legend/#", json!("fly"), "unknown_animation", "maps.m.legend"),
            ("/maps/m/legend", json!({"#": "still", "ab": "still"}), "bad_legend", "maps.m.legend"),
            ("/maps/m/legend", json!({"#": "still", ".": "still"}), "bad_legend", "maps.m.legend"),
            ("/maps/m/platforms", json!("="), "unknown_tile", "maps.m.platforms"),
            ("/maps/m/rim/width", json!(0.5), "out_of_range", "maps.m.rim.width"),
            ("/maps/m/rim/color", json!([1, -1, 1]), "out_of_range", "maps.m.rim.color"),
            ("/maps/m/rows/1", json!("#"), "uneven_rows", "maps.m.rows[1]"),
            ("/maps/m/rows/1", json!("#?."), "unknown_tile", "maps.m.rows[1]"),
            ("/maps/m/rows", json!([]), "bad_map_size", "maps.m.rows"),
            ("/maps/m/rows", json!(["#".repeat(1025)]), "bad_map_size", "maps.m.rows"),
            ("/entities/0/sprite/sheet", json!("b"), "unknown_sheet", "entities[0].sprite.sheet"),
            (
                "/entities/0/sprite/animation",
                json!("fly"),
                "unknown_animation",
                "entities[0].sprite.animation",
            ),
        ];
        let codes = |scene: &Value| -> Vec<_> {
            let found = parse_scene(&scene.to_string()).unwrap_err();
            found.into_iter().map(|it| (it.code, it.path)).collect()
        };
        for (pointer, value, code, path) in cases {
            let mut scene = good.clone();
            *scene.pointer_mut(pointer).unwrap() = value;
            assert_eq!(codes(&scene), [(code, path.to_string())], "{pointer}");
        }
        let mut two = good.clone();
        two["entities"][0]["map"] = json!("m");
        assert_eq!(codes(&two), [("several_looks", entity.to_string())]);
        two["entities"][0]["map"] = json!("n");
        assert_eq!(codes(&two)[1], ("unknown_map", format!("{entity}.map")));
        let sheet = good["sheets"]["a"].clone();
        good["sheets"] = (0..=MAX_SHEETS).map(|index| (index.to_string(), sheet.clone())).collect();
        assert_eq!(codes(&good)[0], ("too_many_sheets_or_maps", "sheets".to_string()));
    }

    #[test]
    fn says_where_each_mistake_of_a_puppet_is() {
        let mut good = scene();
        good["sheets"] = json!({"parts": {"image": "a.png", "cell": [8, 8],
            "animations": {"arm": {"cells": [0]}, "fist": {"cells": [1]}}}});
        good["puppets"] = json!({"hero": {"sheet": "parts", "height": 100,
            "bones": {"chest": {"at": [0, 60]}, "arm": {"at": [5, 90], "of": "chest"},
                      "forearm": {"at": [5, 70], "of": "arm"}},
            "parts": [{"name": "arm", "drawing": "arm", "at": [5, 70], "bones": ["arm", "forearm"]}],
            "animations": {"wave": {"ticks": 60, "poses": [
                {"tick": 0, "turn": {"arm": 0}},
                {"tick": 30, "turn": {"arm": 90}, "move": {"chest": [0, 2]}, "way": "straight",
                 "scale": {"forearm": [1, 1.2]}, "drawing": {"arm": "fist"}}]}}}});
        good["entities"][0]["puppet"] = json!({"name": "hero", "turn": {"arm": 5}});
        good["entities"][0]["animation"] = json!({"name": "wave"});
        let read = parse_scene(&good.to_string()).unwrap();
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);

        let hero = "puppets.hero";
        let cases = [
            ("sheet", json!("b"), "unknown_sheet", "sheet"),
            ("height", json!(0), "bad_puppet", "height"),
            ("parts", json!([]), "bad_puppet", "parts"),
            ("bones/arm/of", json!("leg"), "unknown_bone", "bones.arm.of"),
            ("bones/chest/of", json!("forearm"), "bones_in_a_circle", "bones.arm.of"),
            ("bones/arm/at", json!([1e9, 0]), "bad_puppet", "bones.arm.at"),
            ("bones/forearm/of", json!("chest"), "bones_not_in_a_row", "parts[0].bones"),
            ("parts/0/bones", json!(["leg"]), "unknown_bone", "parts[0].bones"),
            ("parts/0/bones", json!([]), "bad_puppet", "parts[0].bones"),
            ("parts/0/drawing", json!("leg"), "unknown_animation", "parts[0].drawing"),
            ("parts/0/scale", json!([1, 0]), "bad_puppet", "parts[0].scale"),
            ("parts/0/bend", json!(0), "bad_puppet", "parts[0].bend"),
            ("parts/0/color", json!([1, 2, 1]), "bad_color", "parts[0].color"),
            ("animations/wave/ticks", json!(20), "bad_pose_tick", "animations.wave.poses[1].tick"),
            ("animations/wave/poses", json!([]), "bad_puppet", "animations.wave.poses"),
            (
                "animations/wave/poses/0/turn",
                json!({"leg": 3}),
                "unknown_bone",
                "animations.wave.poses[0].turn",
            ),
            (
                "animations/wave/poses/0/turn",
                json!({"arm": 9999}),
                "bad_puppet",
                "animations.wave.poses[0].turn.arm",
            ),
            (
                "animations/wave/poses/1/drawing",
                json!({"leg": "fist"}),
                "unknown_part",
                "animations.wave.poses[1].drawing",
            ),
            (
                "animations/wave/poses/1/drawing",
                json!({"arm": "leg"}),
                "unknown_animation",
                "animations.wave.poses[1].drawing.arm",
            ),
        ];
        let codes = |scene: &Value| -> Vec<_> {
            let found = parse_scene(&scene.to_string()).unwrap_err();
            found.into_iter().map(|it| (it.code, it.path)).collect()
        };
        for (pointer, value, code, path) in cases {
            let mut scene = good.clone();
            let puppet = &mut scene["puppets"]["hero"];
            let (folder, field) = pointer.rsplit_once('/').unwrap_or(("", pointer));
            let folder = if folder.is_empty() { String::new() } else { format!("/{folder}") };
            puppet.pointer_mut(&folder).unwrap()[field] = value;
            assert_eq!(codes(&scene), [(code, format!("{hero}.{path}"))], "{pointer}");
        }
        let two = json!([good["puppets"]["hero"]["parts"][0], good["puppets"]["hero"]["parts"][0]]);
        for (pointer, value, code, path) in [
            ("/puppets/hero/parts", two, "duplicate_part", "puppets.hero.parts[1].name"),
            ("/entities/0/puppet/name", json!("b"), "unknown_puppet", "entities[0].puppet.name"),
            (
                "/entities/0/puppet/turn",
                json!({"leg": 1}),
                "unknown_bone",
                "entities[0].puppet.turn",
            ),
            (
                "/entities/0/animation/name",
                json!("run"),
                "unknown_animation",
                "entities[0].animation.name",
            ),
        ] {
            let mut scene = good.clone();
            *scene.pointer_mut(pointer).unwrap() = value;
            assert_eq!(codes(&scene), [(code, path.to_string())], "{pointer}");
        }
        good["entities"][0]["sprite"] = json!({"sheet": "parts", "animation": "arm"});
        assert_eq!(codes(&good), [("several_looks", "entities[0]".to_string())]);
    }

    #[test]
    fn says_where_each_mistake_of_the_sun_is() {
        let sun = json!({"direction": [0, 2, 0], "color": [1, 1, 1], "ambient": [0, 0, 0]});
        let read = |field: &str, value: Value| {
            let mut scene = scene();
            scene["sun"] = sun.clone();
            scene["sun"][field] = value;
            parse_scene(&scene.to_string())
        };
        assert!(read("shadows", json!(true)).unwrap().sun.unwrap().shadows);
        let ends = read("shadow_ends", json!([2, 8.5, 40])).unwrap().sun.unwrap().shadow_ends;
        assert_eq!(ends, Some([2.0, 8.5, 40.0]));
        for (field, value, code) in [
            ("direction", json!([0, 0, 0]), "bad_sun_direction"),
            ("direction", json!([0, 1e30, 0]), "out_of_range"),
            ("color", json!([200, 0, 0]), "bad_light"),
            ("ambient", json!([0, -1, 0]), "bad_light"),
            ("shadow_ends", json!([2, 2, 40]), "bad_shadow_ends"),
            ("shadow_ends", json!([0, 8, 40]), "bad_shadow_ends"),
            ("shadow_ends", json!([2, 8, 1e9]), "bad_shadow_ends"),
        ] {
            let found = read(field, value).unwrap_err();
            assert_eq!((found[0].code, &found[0].path), (code, &format!("sun.{field}")));
        }
    }

    #[test]
    fn says_where_each_mistake_of_a_lamp_is() {
        let mut scene = scene();
        scene["entities"][0]["lamp"] = json!({"color": [9, 4, 1], "reach": 8});
        assert!(parse_scene(&scene.to_string()).is_ok());
        for (field, value, code) in [
            ("color", json!([-1, 0, 0]), "bad_light"),
            ("reach", json!(0), "bad_reach"),
            ("softness", json!(11), "bad_softness"),
            ("softness", json!(0.3), "bad_softness"),
        ] {
            let mut bad = scene.clone();
            bad["entities"][0]["lamp"][field] = value;
            let found = parse_scene(&bad.to_string()).unwrap_err();
            assert_eq!(
                (found[0].code, &*found[0].path),
                (code, &*format!("entities[0].lamp.{field}"))
            );
        }
        scene["entities"][0]["lamp"]["flat_shadows"] = json!(true);
        scene["entities"][0]["lamp"]["softness"] = json!(0.3);
        assert!(parse_scene(&scene.to_string()).is_ok());
        scene["entities"][0]["blocks_light"] = json!(true);
        let found = parse_scene(&scene.to_string()).unwrap_err();
        assert_eq!(
            (found[0].code, &*found[0].path),
            ("nothing_blocks_light", "entities[0].blocks_light")
        );
    }

    #[test]
    fn says_where_each_mistake_of_an_expression_is() {
        let mut good = scene();
        good["models"] = json!({"hero": "hero.glb"});
        good["entities"][0]["model"] = json!("hero");
        good["entities"][0]["expression"] = json!({"smile": 0.7, "jaw_open": 1});
        let read = parse_scene(&good.to_string()).unwrap();
        assert_eq!(read.entities[0].expression["smile"], 0.7);
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);
        let codes = |scene: &Value| -> Vec<_> {
            let found = parse_scene(&scene.to_string()).unwrap_err();
            found.into_iter().map(|it| (it.code, it.path)).collect()
        };
        let path = "entities[0].expression";
        let many: BTreeMap<_, _> = (0..257).map(|it| (format!("s{it}"), 0.5)).collect();
        for (value, code, place) in [
            (json!({"Smile": 1}), "bad_name", String::new()),
            (json!({"smile": 1.1}), "out_of_range", ".smile".to_string()),
            (json!({"smile": -0.1}), "out_of_range", ".smile".to_string()),
            (json!(many), "too_many_shapes", String::new()),
        ] {
            let mut scene = good.clone();
            scene["entities"][0]["expression"] = value;
            assert_eq!(codes(&scene), [(code, format!("{path}{place}"))]);
        }
        good["entities"][0].as_object_mut().unwrap().remove("model");
        assert_eq!(codes(&good), [("expression_without_model", path.to_string())]);
    }

    #[test]
    fn says_where_each_mistake_of_an_animation_is() {
        let mut good = scene();
        good["models"] = json!({"hero": "hero.glb"});
        good["entities"][0]["model"] = json!("hero");
        good["entities"][0]["animation"] = json!({"name": "walk"});
        let read = parse_scene(&good.to_string()).unwrap();
        assert_eq!(read.entities[0].animation.as_ref().unwrap().speed, 1.0);
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);
        let codes = |scene: &Value| -> Vec<_> {
            let found = parse_scene(&scene.to_string()).unwrap_err();
            found.into_iter().map(|it| (it.code, it.path)).collect()
        };
        for (field, value, code) in [
            ("name", json!("Walk 1"), "bad_name"),
            ("speed", json!(-1), "bad_animation"),
            ("speed", json!(101), "bad_animation"),
            ("offset", json!(-1), "bad_animation"),
            ("fade", json!(2_000_000), "bad_animation"),
        ] {
            let mut scene = good.clone();
            scene["entities"][0]["animation"][field] = value;
            assert_eq!(codes(&scene), [(code, format!("entities[0].animation.{field}"))]);
        }
        let mut scene = good.clone();
        scene["entities"][0]["animation"]["replaced"] =
            json!([{"animation": {"name": "run"}, "end": 1}]);
        let place = "entities[0].animation.replaced".to_string();
        assert_eq!(codes(&scene), [("bad_animation", place)], "only the game writes it");
        good["entities"][0].as_object_mut().unwrap().remove("model");
        let path = "entities[0].animation".to_string();
        assert_eq!(codes(&good), [("animation_without_model", path)]);
    }

    #[test]
    fn an_effect_names_those_that_it_shows_with_it() {
        let mut good = scene();
        let puff = json!({"count": 9, "life": 1, "size": [1, 2], "color": [[1, 1, 1], [1, 1, 1]]});
        good["effects"] = json!({"fire": puff, "smoke": puff, "embers": puff});
        good["effects"]["fire"]["with"] = json!(["smoke", "embers"]);
        assert!(parse_scene(&good.to_string()).is_ok());
        for (effect, with, code) in [
            ("fire", json!(["ash"]), "unknown_effect"),
            ("smoke", json!(["fire"]), "effect_with_others"),
        ] {
            let mut bad = good.clone();
            bad["effects"][effect]["with"] = with;
            let found = parse_scene(&bad.to_string()).unwrap_err();
            let place = format!("effects.{effect}.with[0]");
            assert!(found.iter().any(|it| it.code == code && it.path == place), "{found:?}");
        }
        good["effects"]["embers"]["once"] = json!(true);
        good["effects"]["embers"]["begun"] = json!(true);
        assert_eq!(parse_scene(&good.to_string()).unwrap_err()[0].path, "effects.embers.begun");
    }

    #[test]
    fn says_where_each_mistake_of_an_effect_is() {
        let effect =
            json!({"count": 9, "life": 1, "size": [1, 2], "color": [[1, 1, 1], [50, 0, 0]]});
        let mut good = scene();
        good["effects"] = json!({"fire": effect});
        good["entities"][0]["emitter"] = json!({"effect": "fire"});
        let read = parse_scene(&good.to_string()).unwrap();
        assert_eq!(read.effects["fire"].opacity, [1.0, 0.0]);
        for (image, code, at) in [
            (json!({"sheet": "b", "animation": "burn"}), "unknown_sheet", "sheet"),
            (json!({"sheet": "a", "animation": "melt"}), "unknown_animation", "animation"),
        ] {
            let mut bad = good.clone();
            let burn = json!({"burn": {"cells": [0]}});
            bad["sheets"] = json!({"a": {"image": "a.png", "cell": [8, 8], "animations": burn}});
            bad["effects"]["fire"]["image"] = json!({"sheet": "a", "animation": "burn"});
            assert!(parse_scene(&bad.to_string()).is_ok());
            bad["effects"]["fire"]["image"] = image;
            let found = parse_scene(&bad.to_string()).unwrap_err();
            let path = format!("effects.fire.image.{at}");
            assert_eq!((found[0].code, &*found[0].path), (code, &*path));
        }
        for (field, value, path) in [
            ("count", json!(0), "count"),
            ("count", json!(10_001), "count"),
            ("life", json!(0), "life"),
            ("spread", json!(181), "spread"),
            ("speed", json!([2, 1]), "speed"),
            ("gravity", json!([0, 2000, 0]), "gravity"),
            ("size", json!([-1, 1]), "size"),
            ("color", json!([[0, 0, 0], [0, 0, 101]]), "color"),
            ("opacity", json!([0, 2]), "opacity"),
            ("ragged", json!(1.5), "ragged"),
            ("stretch", json!(0.5), "stretch"),
            ("drag", json!(-1), "drag"),
            ("swirl", json!(1001), "swirl"),
            ("spin", json!([20, 10]), "spin"),
            ("wind", json!(1.5), "wind"),
            ("within", json!(1.5), "within"),
        ] {
            let mut bad = good.clone();
            bad["effects"]["fire"][field] = value;
            let found = parse_scene(&bad.to_string()).unwrap_err();
            assert_eq!(
                (found[0].code, &*found[0].path),
                ("bad_effect", &*format!("effects.fire.{path}"))
            );
        }
        let mut bad = good.clone();
        bad["effects"]["fire"]["speed"] = json!([1, 1]);
        bad["effects"]["fire"]["direction"] = json!([0, 0, 0]);
        assert_eq!(parse_scene(&bad.to_string()).unwrap_err()[0].path, "effects.fire.direction");
        good["entities"][0]["emitter"]["effect"] = json!("smoke");
        let found = parse_scene(&good.to_string()).unwrap_err();
        assert_eq!(
            (found[0].code, &*found[0].path),
            ("unknown_effect", "entities[0].emitter.effect")
        );
    }

    #[test]
    fn says_where_each_mistake_of_the_fog_and_the_look_is() {
        let read = |field: &str, value: Value| {
            let mut scene = scene();
            scene[field] = value;
            parse_scene(&scene.to_string())
        };
        let good = read("fog", json!({"visibility": 80, "color": [0, 0, 1], "height": 3}));
        assert_eq!(good.unwrap().fog.unwrap().height, Some(3.0));
        assert_eq!(read("look", json!({})).unwrap().look, Some(Look::default()));
        let look = read("look", json!({"auto_exposure": {}})).unwrap().look.unwrap();
        assert_eq!(look.auto_exposure, Some(AutoExposure::default()));
        for (field, value, code, path) in [
            ("fog", json!({"visibility": 0}), "bad_fog", "fog.visibility"),
            ("fog", json!({"visibility": 9, "height": -1}), "bad_fog", "fog.height"),
            ("fog", json!({"visibility": 9, "color": [2, 0, 0]}), "bad_color", "fog.color"),
            (
                "sky",
                json!({"top": [0, 0, 101], "horizon": [0, 0, 0], "ground": [0, 0, 0]}),
                "bad_light",
                "sky.top",
            ),
            ("look", json!({"exposure": 101}), "bad_look", "look.exposure"),
            ("look", json!({"auto_exposure": {"most": 0}}), "bad_look", "look.auto_exposure.most"),
            (
                "look",
                json!({"auto_exposure": {"least": 2, "most": 1}}),
                "bad_look",
                "look.auto_exposure.least",
            ),
            (
                "look",
                json!({"auto_exposure": {"darken_seconds": -1}}),
                "bad_look",
                "look.auto_exposure.darken_seconds",
            ),
            ("look", json!({"glow": 1.5}), "bad_look", "look.glow"),
            ("look", json!({"focus": {"on": []}}), "bad_look", "look.focus.on"),
            ("look", json!({"focus": {"on": vec!["a"; 17]}}), "bad_look", "look.focus.on"),
            ("look", json!({"rain": {"wet": 1.5}}), "bad_look", "look.rain.wet"),
            ("look", json!({"rain": {"wet": 1, "falling": -1}}), "bad_look", "look.rain.falling"),
            ("other_looks", json!([{}, {"glow": 1.5}]), "bad_look", "other_looks[1].glow"),
            ("other_looks", json!(vec![json!({}); 9]), "too_many_looks", "other_looks"),
            ("look", json!({"saturation": 2.5}), "bad_look", "look.saturation"),
            ("look", json!({"contrast": 0}), "bad_look", "look.contrast"),
            ("look", json!({"tint": [1, 1, 2]}), "bad_color", "look.tint"),
        ] {
            let found = read(field, value).unwrap_err();
            assert_eq!((found[0].code, found[0].path.as_str()), (code, path));
        }
    }

    #[test]
    fn says_where_each_mistake_of_the_materials_is() {
        let read = |place: &str, value: Value| {
            let mut scene = scene();
            scene["materials"] = json!({"lava": {"file": "lava.wgsl",
                "numbers": {"heat": 0.5, "tint": [1, 0, 0]}}});
            scene["entities"][0]["material"] = json!({"name": "lava", "numbers": {"heat": 2}});
            if !place.is_empty() {
                let (parent, field) = place.rsplit_once('/').unwrap();
                scene.pointer_mut(parent).unwrap()[field] = value;
            }
            parse_scene(&scene.to_string())
        };
        let good = read("", json!(0)).unwrap();
        let coat = good.entities[0].material.as_ref().unwrap();
        assert_eq!(coat.numbers["heat"].parts(), [2.0]);
        assert_eq!(serde_json::to_value(coat).unwrap()["numbers"], json!({"heat": 2.0}));
        let many: serde_json::Map<_, _> = (0..33).map(|it| (format!("n{it}"), json!(1))).collect();
        let images: serde_json::Map<_, _> =
            (0..17).map(|it| (format!("n{it}"), json!({"file": "a.png"}))).collect();
        let (own, all) = ("/entities/0/material", "/materials/lava/numbers");
        for (place, value, code, path) in [
            (format!("{own}/name"), json!("ice"), "unknown_material", "entities[0].material.name"),
            (
                format!("{own}/numbers/heat"),
                json!([1, 2]),
                "wrong_material_number",
                "entities[0].material.numbers.heat",
            ),
            (
                format!("{own}/numbers/cold"),
                json!(1),
                "wrong_material_number",
                "entities[0].material.numbers.cold",
            ),
            (
                format!("{all}/heat"),
                json!(2_000_000),
                "bad_material_number",
                "materials.lava.numbers.heat",
            ),
            (format!("{all}/9a"), json!(1), "bad_material_name", "materials.lava.numbers.9a"),
            (
                "/materials/lava/corners".into(),
                json!({"cells": 0, "reach": 1}),
                "bad_material_corners",
                "materials.lava.corners",
            ),
            (
                "/materials/lava/images".into(),
                json!({"Moss": {"file": "a.png"}}),
                "bad_material_name",
                "materials.lava.images.Moss",
            ),
            (
                "/materials/lava/images".into(),
                json!(images),
                "too_many_material_images",
                "materials.lava.images",
            ),
            (all.into(), json!(many), "too_many_material_numbers", "materials.lava.numbers"),
            (
                "/entities/0/water".into(),
                json!({}),
                "material_without_shape",
                "entities[0].material",
            ),
        ] {
            let found = read(&place, value).unwrap_err();
            assert_eq!((found[0].code, found[0].path.as_str()), (code, path));
        }
        let mut scene = scene();
        scene["models"] = json!({"glass": "glass.glb"});
        scene["materials"] = json!({"clear": {"file": "clear.wgsl", "sees_behind": true}});
        scene["entities"][0]["material"] = json!({"name": "clear"});
        assert!(parse_scene(&scene.to_string()).unwrap().materials["clear"].sees_behind);
        let film = json!({"name": "clear"});
        for (materials, films, code, path) in [
            (true, json!([{"name": "none"}]), "unknown_material", "look.films[0].name"),
            (true, json!(vec![&film; 9]), "too_many_films", "look.films"),
            (false, json!([&film]), "film_that_sees_nothing", "look.films[0]"),
        ] {
            let mut scene = scene.clone();
            scene["materials"]["clear"]["sees_behind"] = json!(materials);
            scene["look"] = json!({"films": films});
            let found = parse_scene(&scene.to_string()).unwrap_err();
            assert_eq!((found[0].code, found[0].path.as_str()), (code, path));
        }
        scene["entities"][0]["model"] = json!("glass");
        let found = parse_scene(&scene.to_string()).unwrap_err();
        assert_eq!(found[0].code, "model_that_sees_behind");
        scene["materials"] = json!({"clear": {"file": "clear.wgsl", "reads_grid": true}});
        let found = parse_scene(&scene.to_string()).unwrap_err();
        assert_eq!((found.len(), found[0].code), (1, "model_that_reads_a_grid"));
        scene["materials"] = json!({"clear": {"file": "clear.wgsl", "fills": true}});
        let found = parse_scene(&scene.to_string()).unwrap_err();
        assert_eq!((found.len(), found[0].code), (1, "fill_without_box"));
        scene["entities"][0].as_object_mut().unwrap().remove("model");
        scene["entities"][0]["shape"] = json!("box");
        assert!(parse_scene(&scene.to_string()).unwrap().materials["clear"].fills);
        scene["materials"]["clear"]["sees_behind"] = json!(true);
        let found = parse_scene(&scene.to_string()).unwrap_err();
        assert_eq!((found.len(), found[0].code), (1, "fill_with_a_surface"));
    }

    #[test]
    fn says_where_each_mistake_of_the_texts_is() {
        let read = |change: Value| {
            let mut scene = scene();
            scene["fonts"] = json!({"a": "a.ttf"});
            let mut text = json!({"text": "Hi", "font": "a", "place": "top", "size": 0.1});
            text.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            scene["texts"] = json!({"t": text});
            parse_scene(&scene.to_string())
        };
        assert_eq!(read(json!({})).unwrap().texts["t"].color, [1.0; 3]);
        for (change, code, path) in [
            (json!({"font": "b"}), "unknown_font", "texts.t.font"),
            (json!({"size": 0}), "bad_text", "texts.t.size"),
            (json!({"offset": [0, 3]}), "bad_text", "texts.t.offset"),
            (json!({"color": [2, 0, 0]}), "bad_color", "texts.t.color"),
            (json!({"outline": [2, 0, 0]}), "bad_color", "texts.t.outline"),
            (json!({"text": "a".repeat(2_001)}), "text_too_long", "texts.t.text"),
        ] {
            let found = read(change).unwrap_err();
            assert_eq!((found[0].code, found[0].path.as_str()), (code, path));
        }
    }

    #[test]
    fn says_where_each_mistake_of_a_menu_is() {
        let read = |place: &str, value: Value| {
            let mut scene = scene();
            scene["fonts"] = json!({"a": "a.ttf"});
            let entry = |name: &str| json!({"name": name, "text": name});
            scene["menus"] = json!({"m": {"font": "a", "size": 0.1, "title": "Pause",
                "entries": [entry("on"), entry("off")]}});
            if !place.is_empty() {
                *scene.pointer_mut("/menus/m").unwrap().pointer_mut(place).unwrap() = value;
            }
            parse_scene(&scene.to_string())
        };
        assert!(read("", json!(0)).unwrap().menus["m"].can_go_back);
        let long = "a".repeat(2_001);
        for (place, value, code, path) in [
            ("/font", json!("b"), "unknown_font", "menus.m.font"),
            ("/size", json!(0), "bad_text", "menus.m.size"),
            ("/entries", json!([]), "bad_menu", "menus.m.entries"),
            ("/entries/1/name", json!("on"), "duplicate_id", "menus.m.entries[1].name"),
            ("/entries/1/name", json!("O"), "bad_name", "menus.m.entries[1].name"),
            ("/entries/1/text", json!(long), "text_too_long", "menus.m.entries[1].text"),
            ("/title", json!(long), "text_too_long", "menus.m.title"),
            ("/title", json!("a\nb"), "bad_menu", "menus.m.title"),
        ] {
            let found = read(place, value).unwrap_err();
            let found: Vec<_> = found.iter().map(|it| (it.code, it.path.as_str())).collect();
            assert_eq!(found, [(code, path)]);
        }
        let entry = |index: usize| {
            let text = if index == 49 { &long } else { "a" };
            json!({"name": format!("e{index}"), "text": text})
        };
        let most: Vec<_> = (0..50).map(entry).collect();
        let found = read("/entries", json!(most)).unwrap_err();
        assert_eq!(found[0].path, "menus.m.entries[49].text", "the last one, under a title");
    }

    #[test]
    fn says_where_each_mistake_of_a_label_is() {
        let read = |change: Value| {
            let mut scene = scene();
            scene["fonts"] = json!({"a": "a.ttf"});
            let mut label = json!({"text": "Hi", "font": "a", "size": 0.1});
            label.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
            scene["entities"][0]["label"] = label;
            parse_scene(&scene.to_string())
        };
        assert!(read(json!({"place": "above"})).is_ok());
        for (change, code, field) in [
            (json!({"font": "b"}), "unknown_font", "font"),
            (json!({"size": 0}), "bad_text", "size"),
            (json!({"color": [2, 0, 0]}), "bad_color", "color"),
        ] {
            let found = read(change).unwrap_err();
            assert_eq!(found[0].code, code);
            assert_eq!(found[0].path, format!("entities[0].label.{field}"));
        }
    }

    #[test]
    fn says_why_something_cannot_break() {
        let mut good = scene();
        good["physics"] = json!({"space": "3d"});
        good["entities"][0]["physics"] = json!({"motion": "fixed"});
        good["entities"][0]["breaks"] = json!({});
        let read = parse_scene(&good.to_string()).unwrap();
        let breaks = read.entities[0].breaks.as_ref().unwrap();
        assert_eq!((breaks.pieces, breaks.hit_speed, breaks.lasts), (12, None, None));
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);
        let codes = |field: &str, value: Value| -> Vec<_> {
            let mut bad = good.clone();
            bad["entities"][0][field] = value;
            let found = parse_scene(&bad.to_string()).unwrap_err();
            found.into_iter().map(|it| (it.code, it.path)).collect()
        };
        for (field, value) in [
            ("pieces", json!(1)),
            ("pieces", json!(MAX_PIECES + 1)),
            ("hit_speed", json!(0.1)),
            ("hit_speed", json!(500)),
            ("lasts", json!(-1)),
            ("lasts", json!(3601)),
        ] {
            let path = format!("entities[0].breaks.{field}");
            assert_eq!(codes("breaks", json!({field: value})), [("out_of_range", path)]);
        }
        let at = |code: &'static str, field: &str| [(code, format!("entities[0].{field}"))];
        assert_eq!(codes("physics", Value::Null), at("breaks_without_physics", "breaks"));
        let smoke = json!({"volume": 9, "life": 9});
        assert_eq!(codes("smoke", smoke), at("only_shapes_break", "breaks"));
        assert_eq!(codes("room", json!(true)), at("only_shapes_break", "breaks"));
        assert_eq!(codes("cloth", json!({})), at("only_shapes_break", "breaks"));
        assert_eq!(codes("size", json!([2000, 1, 1])), at("too_large_to_break", "size"));

        let count = (MAX_SCENE_PIECES / MAX_PIECES) as usize;
        let many = |count: usize| {
            let entities = (0..count).map(|index| {
                let mut entity = good["entities"][0].clone();
                (entity["id"], entity["position"][0]) = (json!(format!("a{index}")), json!(index));
                entity["breaks"]["pieces"] = json!(MAX_PIECES);
                entity
            });
            let mut scene = good.clone();
            scene["entities"] = entities.collect();
            parse_scene(&scene.to_string())
        };
        assert!(many(count).is_ok());
        assert_eq!(many(count + 1).unwrap_err()[0].code, "too_many_pieces");
    }

    #[test]
    fn says_where_each_mistake_of_a_smoke_is() {
        let mut good = scene();
        good["physics"] = json!({"space": "3d"});
        good["entities"][0]["smoke"] = json!({"volume": 200, "life": 18});
        let read = parse_scene(&good.to_string()).unwrap();
        let smoke = read.entities[0].smoke.as_ref().unwrap();
        assert_eq!((smoke.fill, smoke.visibility, smoke.start), (1.0, 1.0, 0));
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);
        let codes = |scene: &Value| -> Vec<_> {
            let found = parse_scene(&scene.to_string()).unwrap_err();
            found.into_iter().map(|it| (it.code, it.path)).collect()
        };
        let at = |field: &str| format!("entities[0].smoke.{field}");
        let wrong = [("volume", 0.0), ("volume", 1001.0), ("life", 0.0), ("fill", 0.0)];
        for (field, value) in wrong.into_iter().chain([("visibility", 0.0)]) {
            let mut bad = good.clone();
            bad["entities"][0]["smoke"][field] = json!(value);
            assert_eq!(codes(&bad), [("bad_smoke", at(field))]);
        }
        let mut bad = good.clone();
        bad["entities"][0]["smoke"]["color"] = json!([2, 0, 0]);
        assert_eq!(codes(&bad), [("bad_color", at("color"))]);
        for physics in [Value::Null, json!({"space": "2d"})] {
            let mut bad = good.clone();
            bad["physics"] = physics;
            let path = "entities[0].smoke".to_string();
            assert_eq!(codes(&bad), [("smoke_without_physics", path)]);
        }
        let mut entity = good["entities"][0].clone();
        entity["smoke"]["volume"] = json!(1000);
        let many = (0..5).map(|index| {
            let mut entity = entity.clone();
            entity["id"] = json!(format!("s{index}"));
            entity
        });
        good["entities"] = many.collect();
        assert_eq!(codes(&good), [("too_much_smoke", "entities".to_string())]);
    }

    #[test]
    fn fixed_things_may_be_larger_and_only_dynamic_ones_are_fast() {
        let codes = |motion, fast, side| {
            let physics = EntityPhysics { fast, ..EntityPhysics::new(motion) };
            let found = physics.mistakes("a", Shape::Box, [1.0, side, 1.0], None);
            found.iter().map(|found| found.code).collect::<Vec<_>>()
        };
        assert!(codes(Motion::Dynamic, true, 1_000.0).is_empty());
        assert!(codes(Motion::Fixed, false, 10_000.0).is_empty());
        assert_eq!(codes(Motion::Fixed, false, 10_001.0), ["bad_solid_size"]);
        assert_eq!(codes(Motion::Kinematic, true, 1.0), ["fast_is_for_dynamic"]);
        let found =
            EntityPhysics::new(Motion::Fixed).mistakes("a", Shape::Ball, [1.0, 2.0, 1.0], None);
        assert_eq!(found[0].code, "size_does_not_fit_shape");
    }

    #[test]
    fn only_a_character_climbs_and_within_its_limits() {
        let codes = |motion: &str, character: Value| {
            let mut scene = scene();
            scene["physics"] = json!({"space": "3d"});
            scene["entities"][0]["physics"] = json!({"motion": motion, "character": character});
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.into_iter().map(|found| (found.code, found.path)).collect::<Vec<_>>()
        };
        for good in [json!({}), json!({"step": 0}), json!({"step": 100, "slope": 89}), json!(null)]
        {
            assert_eq!(codes("character", good.clone()), [], "{good}");
        }
        let path = |field: &str| format!("entities[0].physics.character{field}");
        for (field, bad) in [("step", -0.1), ("step", 100.1), ("slope", -1.0), ("slope", 90.0)] {
            let found = codes("character", json!({field: bad}));
            assert_eq!(found, [("out_of_range", path(&format!(".{field}")))], "{bad}");
        }
        assert_eq!(codes("dynamic", json!({})), [("not_a_character", path(""))]);
        let person = EntityPhysics::new(Motion::Character);
        let found = person.mistakes("a", Shape::Box, [1.0, 1_001.0, 1.0], None);
        assert_eq!(found[0].code, "bad_solid_size");
    }

    #[test]
    fn refuses_too_many_entities_inside_each_other() {
        let codes = |motion: &str, count: u16, space: &str, gap: f32, turn: f32| {
            let mut scene = scene();
            scene["physics"] = json!({"space": space});
            let entity = |i: u16| {
                json!({"id": format!("e{i}"), "position": [0, 0, f32::from(i) * gap],
                       "size": [1, 1, 1], "rotation": [0, 0, turn], "color": [0, 0, 0],
                       "physics": {"motion": motion}})
            };
            scene["entities"] = (0..count).map(entity).collect();
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.iter().map(|found| found.code).collect::<Vec<_>>()
        };
        // 142 things make 10,011 pairs.
        assert!(codes("dynamic", 141, "3d", 0.0, 0.0).is_empty());
        for turn in [0.0, 45.0] {
            assert_eq!(codes("dynamic", 142, "3d", 0.0, turn), ["too_many_overlaps"]);
            assert_eq!(codes("dynamic", 142, "2d", 2.0, turn), ["too_many_overlaps"]);
        }
        assert!(codes("dynamic", 1_000, "3d", 1.0, 0.0).is_empty(), "they only touch");
        assert!(codes("fixed", 1_000, "3d", 0.0, 0.0).is_empty());
    }

    #[test]
    fn what_breaks_counts_once_for_each_piece_inside_another() {
        let codes = |count: u16, gap: f32| {
            let mut scene = scene();
            scene["physics"] = json!({"space": "3d"});
            let entity = |i: u16| {
                json!({"id": format!("e{i}"), "position": [0, 0, f32::from(i) * gap],
                       "size": [1, 1, 1], "color": [0, 0, 0], "breaks": {"pieces": 64},
                       "physics": {"motion": "fixed"}})
            };
            scene["entities"] = (0..count).map(entity).collect();
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.iter().map(|found| found.code).collect::<Vec<_>>()
        };
        // 14 things make 91 pairs, each with 127 of its pieces.
        assert_eq!(codes(14, 0.0), ["too_many_overlaps"]);
        assert!(codes(12, 0.0).is_empty());
        assert!(codes(150, 1.0).is_empty(), "they only touch");
    }

    #[test]
    fn the_tiles_that_collide_have_limits() {
        let codes = |side: usize, levels: usize, size: f32, motion: &str, things: &[f32]| {
            let mut scene = scene();
            scene["physics"] = json!({"space": "2d"});
            scene["sheets"] = json!({"a": {"image": "a.png", "cell": [8, 8],
                "animations": {"wall": {"cells": [0]}}}});
            scene["maps"] = json!({"m": {"sheet": "a", "legend": {"#": "wall"},
                "rows": vec!["#".repeat(side); side]}});
            let level = |i: usize| {
                json!({"id": format!("m{i}"), "position": [0, 0, 0], "size": [size, size, 1],
                       "color": [0, 0, 0], "map": "m", "physics": {"motion": motion}})
            };
            let thing = |(i, width): (usize, &f32)| {
                json!({"id": format!("e{i}"), "position": [i, 0, 0], "size": [width, 1, 1],
                       "color": [0, 0, 0], "physics": {"motion": "dynamic"}})
            };
            scene["entities"] =
                (0..levels).map(level).chain(things.iter().enumerate().map(thing)).collect();
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.iter().map(|found| found.code).collect::<Vec<_>>()
        };
        assert!(codes(1024, 1, 1_024.0, "fixed", &[]).is_empty(), "the largest map fits");
        assert_eq!(codes(1024, 2, 1_024.0, "fixed", &[]), ["too_many_solid_tiles"]);
        assert_eq!(codes(8, 1, 8.0, "dynamic", &[]), ["map_is_dynamic"]);
        assert!(codes(8, 1, 0.08, "kinematic", &[]).is_empty());
        assert_eq!(codes(8, 1, 0.079, "kinematic", &[]), ["bad_solid_size"]);
        // Maps never notice each other.
        assert!(codes(1, 1_000, 5_000.0, "kinematic", &[1.0; 100]).is_empty());
        assert_eq!(codes(1, 1_000, 5_000.0, "kinematic", &[1.0; 101]), ["too_many_overlaps"]);
        // Each metre of width covers 10,000 tiles.
        assert!(codes(1024, 1, 10.24, "fixed", &[10.0]).is_empty());
        assert_eq!(codes(1024, 1, 10.24, "fixed", &[10.0, 1.0]), ["too_many_overlaps"]);
    }

    #[test]
    fn the_size_must_fit_the_shape() {
        let codes = |shape: &str, size: [f32; 3]| {
            let mut scene = scene();
            scene["entities"][0]["shape"] = json!(shape);
            scene["entities"][0]["size"] = json!(size);
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.iter().map(|found| found.code).collect::<Vec<_>>()
        };
        for (shape, size) in [("box", [1.0, 2.0, 3.0]), ("ball", [2.0; 3]), ("capsule", [1.0; 3])] {
            assert!(codes(shape, size).is_empty(), "{shape}");
        }
        let wrong = [
            ("ball", [1.0, 1.0, 2.0]),
            ("ball", [1.0, 2.0, 1.0]),
            ("capsule", [1.0, 0.9, 1.0]),
            ("capsule", [1.0, 2.0, 1.5]),
        ];
        for (shape, size) in wrong {
            assert_eq!(codes(shape, size), ["size_does_not_fit_shape"], "{shape} {size:?}");
        }
    }

    #[test]
    fn checks_physics() {
        let read = |scene_physics: Value, pointer: &str, value: Value| {
            let mut scene = scene();
            scene["physics"] = scene_physics;
            scene["entities"][0]["physics"] =
                json!({"motion": "dynamic", "density": 5, "friction": 1, "bounce": 1});
            *scene.pointer_mut(pointer).unwrap() = value;
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.into_iter().map(|found| (found.code, found.path)).collect::<Vec<_>>()
        };
        let (flat, full) = (json!({"space": "2d"}), json!({"space": "3d", "gravity": [0, 0, 1]}));
        let entity = "/entities/0/physics";
        for physics in [&flat, &full] {
            assert!(read(physics.clone(), entity, json!({"motion": "fixed"})).is_empty());
            for (name, value) in
                [("density", 0.0), ("density", 1e6), ("friction", -1.0), ("bounce", 1.1)]
            {
                let found = read(physics.clone(), &format!("{entity}/{name}"), json!(value));
                assert_eq!(found, [("out_of_range", format!("entities[0].physics.{name}"))]);
            }
            for side in [0.009, 1_001.0] {
                let found = read(physics.clone(), "/entities/0/size", json!([1, side, 1]));
                assert_eq!(found, [("bad_solid_size", "entities[0].size".to_string())]);
            }
        }
        let codes = |physics: Value, pointer, value| {
            let found = read(physics, pointer, value);
            found.into_iter().map(|(code, _)| code).collect::<Vec<_>>()
        };
        assert_eq!(codes(Value::Null, "/seed", json!(1)), ["scene_without_physics"]);
        let turned = json!([0, 10, 0]);
        assert!(codes(full.clone(), "/entities/0/rotation", turned.clone()).is_empty());
        assert_eq!(
            codes(flat.clone(), "/entities/0/rotation", turned),
            ["turned_out_of_the_plane"]
        );
        for (physics, code) in [
            (json!({"space": "2d", "gravity": [0, 0, 1]}), "gravity_out_of_the_plane"),
            (json!({"space": "3d", "gravity": [0, 1001, 0]}), "out_of_range"),
            (json!({"space": "4d"}), "bad_shape"),
            (json!({"space": {"2d": null}}), "bad_shape"),
            (json!({}), "bad_shape"),
        ] {
            assert_eq!(codes(flat.clone(), "/physics", physics), [code]);
        }
        for physics in
            [json!({}), json!({"motion": "flying"}), json!({"motion": "fixed", "mass": 1})]
        {
            assert_eq!(codes(flat.clone(), entity, physics), ["bad_shape"]);
        }
    }

    #[test]
    fn rejects_duplicates_unknown_fields_and_trailing_text() {
        let entity = scene()["entities"][0].clone();
        let duplicated = codes("/entities", json!([entity, entity]));
        assert_eq!(duplicated, [("duplicate_id", "entities[1].id".to_string())]);

        let mut unknown = scene();
        unknown["gravity"] = json!(9.8);
        assert_eq!(parse_scene(&unknown.to_string()).unwrap_err()[0].code, "bad_shape");
        assert_eq!(parse_scene(&format!("{} x", scene())).unwrap_err()[0].code, "bad_shape");
    }

    #[test]
    fn a_model_needs_a_name_from_the_scene() {
        let mut scene = scene();
        scene["entities"][0]["model"] = json!("robot");
        let codes = |scene: &Value| -> Vec<_> {
            let found = parse_scene(&scene.to_string()).err().unwrap_or_default();
            found.into_iter().map(|found| found.code).collect()
        };
        assert_eq!(codes(&scene), ["unknown_model"]);
        scene["models"] = json!({"robot": "models/robot.glb"});
        assert!(codes(&scene).is_empty());
        scene["models"] = json!({"robot": "models/robot.glb", "same": "models/robot.glb"});
        assert_eq!(codes(&scene), ["repeated_model"]);
        scene["models"] = (0..=MAX_MODELS).map(|i| (format!("m{i}"), json!("a.glb"))).collect();
        assert_eq!(codes(&scene), ["too_many_models"]);
    }

    #[test]
    fn stops_above_the_entity_limit() {
        let many = |count: usize| -> Value {
            (0..count)
                .map(|i| json!({"id": format!("e{i}"), "position": [0, 0, 0], "size": [1, 1, 1], "color": [0, 0, 0]}))
                .collect()
        };
        let mut full = scene();
        full["entities"] = many(MAX_ENTITIES);
        assert!(parse_scene(&full.to_string()).is_ok());
        assert_eq!(codes("/entities", many(MAX_ENTITIES + 1))[0].0, "too_many_entities");
    }

    #[test]
    fn limits_how_much_it_reports_and_quotes() {
        let bad = json!({"id": "A", "position": [0, 0, 0], "size": [1, 1, 1], "color": [0, 0, 0]});
        let found = codes("/entities", vec![bad; 60].into());
        assert_eq!(found.len(), MAX_DIAGNOSTICS + 1);
        assert_eq!(found.last().unwrap().0, "more_mistakes");

        let mut unknown = scene();
        unknown["x".repeat(100_000)] = json!(1);
        assert!(parse_scene(&unknown.to_string()).unwrap_err()[0].message.len() < 400);
        let tags: Vec<String> = (0..17).map(|i| format!("t{i}")).collect();
        assert_eq!(codes("/entities/0/tags", json!(tags))[0].0, "too_many_tags");
    }

    #[test]
    fn refuses_a_log_that_would_take_too_long() {
        let mut scene = parse_scene(&scene().to_string()).unwrap();
        let log = |ticks| InputLog { format: 1, ticks, players: None, spans: Vec::new() };
        assert_eq!(log(MAX_TICKS).check_work(&scene), None);
        scene.entities = vec![scene.entities[0].clone(); MAX_ENTITIES];
        assert_eq!(log(10_000).check_work(&scene), None);
        assert_eq!(log(10_001).check_work(&scene).unwrap().code, "too_much_work");
        let physics = Some(EntityPhysics::new(Motion::Dynamic));
        scene.entities.iter_mut().for_each(|entity| entity.physics.clone_from(&physics));
        assert_eq!(log(1_000).check_work(&scene), None);
        let found = log(1_001).check_work(&scene).unwrap();
        assert!(found.fix.contains("at most 1000 ticks"), "{found:?}");
    }

    fn controls() -> Controls {
        Controls { actions: vec!["jump"], axes: vec!["steer"], players: 1 }
    }

    fn span(from: u64, to: u64, action: &str, axes: &[(&str, f32)]) -> InputSpan {
        let axes = axes.iter().map(|(name, value)| (name.to_string(), *value)).collect();
        InputSpan { from, to, player: 0, actions: [action.to_string()].into(), axes }
    }

    fn log(ticks: u64, spans: Vec<InputSpan>) -> InputLog {
        InputLog { format: 1, ticks, players: None, spans }
    }

    #[test]
    fn checks_input_logs() {
        let codes = |log: InputLog| -> Vec<_> {
            log.validate(&controls()).iter().map(|found| found.code).collect()
        };
        assert!(
            codes(log(MAX_TICKS, vec![span(0, MAX_TICKS, "jump", &[("steer", -1.0)])])).is_empty()
        );
        assert_eq!(codes(log(MAX_TICKS + 1, vec![])), ["too_many_ticks"]);
        assert_eq!(codes(log(5, vec![span(3, 3, "jump", &[])])), ["bad_span"]);
        assert_eq!(codes(log(5, vec![span(0, 6, "jump", &[])])), ["bad_span"]);
        assert_eq!(codes(log(5, vec![span(0, 5, "fly", &[])])), ["unknown_action"]);
        assert_eq!(codes(log(5, vec![span(0, 5, "jump", &[("fly", 1.0)])])), ["unknown_axis"]);
        assert_eq!(codes(log(5, vec![span(0, 5, "jump", &[("steer", 1e9)])])), ["bad_axis_value"]);
        assert_eq!(codes(log(5, vec![span(0, 1, "jump", &[]); MAX_SPANS + 1])), ["too_many_spans"]);
    }

    #[test]
    fn a_log_read_in_order_says_the_same_as_each_of_its_ticks() {
        // Spans of every length that overlap, in no order, of two players.
        let mut log = log(300, Vec::new());
        for index in 0..200_u64 {
            let from = index * 7919 % 290;
            let mut span = span(from, from + 1 + index % 10, "jump", &[("steer", index as f32)]);
            span.player = (index % 2) as usize;
            log.spans.push(span);
        }
        let mut reader = crate::InputReader::new(&log);
        let mut change = 0;
        for tick in 0..300 {
            let before: Vec<_> = [0, 1].map(|player| reader.of_player(player)).into();
            let next = reader.go_to(tick);
            let now: Vec<_> = [0, 1].map(|player| reader.of_player(player)).into();
            assert_eq!(now, [0, 1].map(|player| Some(log.of_player(player, tick))), "tick {tick}");
            assert!(tick >= change || before == now, "tick {tick}");
            change = next;
        }
    }

    #[test]
    fn a_log_says_which_places_are_taken() {
        let controls = Controls { players: 3, ..Controls::default() };
        let there = |players| InputLog { players, ..log(9, Vec::new()) };
        for (players, taken) in [(None, 3), (Some(1), 1), (Some(3), 3)] {
            let log = there(players);
            assert!(log.validate(&controls).is_empty(), "{players:?}");
            let reader = crate::InputReader::new(&log);
            let found = (0..3).filter(|player| reader.of_player(*player).is_some()).count();
            assert_eq!(found, taken, "{players:?}");
        }
        for players in [0, 4] {
            assert_eq!(there(Some(players)).validate(&controls)[0].code, "bad_players");
        }
        let mut second = log(9, vec![InputSpan { player: 1, ..span(0, 9, "jump", &[]) }]);
        second.players = Some(1);
        let controls = Controls { actions: vec!["jump"], ..controls };
        assert_eq!(second.validate(&controls)[0].code, "unknown_player");
    }

    #[test]
    fn many_spans_cannot_all_be_held_at_once() {
        let controls = Controls { actions: vec!["jump"], ..Controls::default() };
        let held = |count: u64, length| {
            let spans = (0..count).map(|from| span(from, from + length, "jump", &[])).collect();
            log(count + length, spans).validate(&controls)
        };
        assert_eq!(held(MAX_SPANS as u64, 10), []);
        assert_eq!(held(MAX_SPANS as u64, 11)[0].code, "too_many_spans_at_once");
        assert_eq!(held(1_000, 1_000), []);
    }

    #[test]
    fn holds_controls_from_the_first_tick_until_before_the_last() {
        let log = log(
            9,
            vec![span(2, 4, "jump", &[("steer", 0.5)]), span(3, 5, "jump", &[("steer", -1.0)])],
        );
        let steer: Vec<_> = (0..6).map(|tick| log.at(tick).axes.get("steer").copied()).collect();
        assert_eq!(steer, [None, None, Some(0.5), Some(-1.0), Some(-1.0), None]);
        assert!(log.at(4).actions.contains("jump") && log.at(5).actions.is_empty());
    }

    #[test]
    fn explains_a_mistake_inside_an_axis_binding() {
        let message = |binding: Value| {
            let text = json!({"format": 1, "axes": {"steer": [binding]}}).to_string();
            parse_bindings(&text, &controls()).unwrap_err().remove(0).message
        };
        let misspelled = message(json!({"source": "mouse:x", "deadzon": 0}));
        assert!(misspelled.contains("unknown field `deadzon`"), "{misspelled}");
        for mixed in [
            json!({}),
            json!({"negative": "key:a"}),
            json!({"source": "mouse:x", "negative": "key:a", "positive": "key:d"}),
            json!({"negative": "key:a", "positive": "key:d", "scale": 2}),
        ] {
            assert!(message(mixed).contains("or only `negative` and `positive`"));
        }
    }

    #[test]
    fn refuses_repeated_names_and_too_many_controls() {
        let text = r#"{"format": 1, "actions": {"jump": ["key:a"], "jump": ["key:b"]}}"#;
        let found = parse_bindings(text, &controls()).unwrap_err();
        assert!(found[0].message.contains("duplicate name `jump`"), "{found:?}");
        let actions = |count| json!({"format": 1, "actions": {"jump": vec!["key:a"; count]}});
        let codes = |count| -> Vec<_> {
            let found = parse_bindings(&actions(count).to_string(), &controls()).unwrap_err();
            found.iter().map(|found| found.code).collect()
        };
        assert_eq!(codes(MAX_CONTROLS), ["unbound"]);
        assert_eq!(codes(MAX_CONTROLS + 1), ["too_many_controls"]);
    }

    #[test]
    fn checks_bindings() {
        let read = |actions: Value, axes: Value| -> Vec<_> {
            let text = json!({"format": 1, "actions": actions, "axes": axes}).to_string();
            let found = parse_bindings(&text, &controls()).err().unwrap_or_default();
            found.into_iter().map(|found| (found.code, found.path)).collect()
        };
        let steer = json!({"steer": [{"source": "wheel:axis_0"}, {"negative": "key:a", "positive": "key:d"}]});
        assert!(read(json!({"jump": ["key:space", "gamepad:-lefty"]}), steer.clone()).is_empty());
        assert_eq!(read(json!({}), steer.clone())[0].0, "unbound");
        assert_eq!(read(json!({"jump": []}), steer.clone())[0].0, "unbound");
        assert_eq!(
            read(json!({"fly": ["key:a"], "jump": ["key:a"]}), steer.clone())[0].0,
            "unknown_action"
        );
        assert_eq!(
            read(json!({"jump": ["space"]}), steer)[0],
            ("bad_control", "actions.jump[0]".to_string())
        );
        let deadzone = json!({"steer": [{"source": "gamepad:leftx", "deadzone": 1}]});
        assert_eq!(
            read(json!({"jump": ["key:a"]}), deadzone)[0],
            ("bad_deadzone", "axes.steer[0]".to_string())
        );
    }

    #[test]
    fn checks_touch_areas() {
        let read = |action: &str, touch: Value| -> Vec<_> {
            let axes = json!({"steer": [{"source": "touch:move.x"}, {"source": "touch:move.y"}]});
            let text =
                json!({"format": 1, "actions": {"jump": [action]}, "axes": axes, "touch": touch});
            let found = parse_bindings(&text.to_string(), &controls()).err().unwrap_or_default();
            found.into_iter().map(|found| (found.code, found.path)).collect()
        };
        let area = |kind: &str, offset: f32, radius: f32| json!({"kind": kind, "corner": "top_left", "offset": [offset, 0.3], "radius": radius});
        let one = |code, path: &str| vec![(code, path.to_string())];
        let stick = area("stick", 0.3, 0.2);
        let jump = area("button", 0.8, 0.2);
        assert_eq!(read("touch:jump", json!({"move": stick, "jump": jump})), []);
        assert_eq!(read("touch:-move.y", json!({"move": stick})), []);
        assert_eq!(
            read("touch:jump", json!({"move": stick})),
            one("bad_control", "actions.jump[0]")
        );
        assert_eq!(
            read("touch:move", json!({"move": stick})),
            one("bad_control", "actions.jump[0]")
        );
        let unused = json!({"move": stick, "fire": jump});
        assert_eq!(read("key:a", unused), one("unused_touch_area", "touch.fire"));
        let only_x = json!({"format": 1, "actions": {"jump": ["touch:-move.x"]}, "axes": {"steer": [{"source": "touch:move.x"}]}, "touch": {"move": stick}});
        assert!(parse_bindings(&only_x.to_string(), &controls()).is_ok());
        for (offset, radius) in [(0.1, 0.2), (0.9, 0.2), (0.3, 0.01), (0.3, -1.0), (0.3, 0.6)] {
            let touch = json!({"move": area("stick", offset, radius)});
            assert_eq!(read("key:a", touch), one("bad_touch_area", "touch.move"));
        }
        let mut said = jump.clone();
        for (text, expected) in
            [("\u{e5cd}", vec![]), ("thirteen long", one("text_too_long", "touch.jump.label.text"))]
        {
            said["label"] = json!({"text": text, "font": "icons"});
            assert_eq!(read("touch:jump", json!({"move": stick, "jump": said})), expected);
        }
        let named = json!({"move": stick, "a.x": jump});
        assert_eq!(read("touch:a.x", named), one("bad_touch_name", "touch.a.x"));
        let unnamed = json!({"move": stick, "": jump});
        assert_eq!(read("touch:", unnamed), one("bad_touch_name", "touch."));
        let many: serde_json::Map<_, _> =
            (0..=MAX_TOUCH_AREAS).map(|it| (it.to_string(), jump.clone())).collect();
        assert_eq!(read("key:a", many.into()), one("too_many_touch_areas", "touch"));
    }

    #[test]
    fn says_where_each_mistake_of_the_water_is() {
        let with = |water: Value| {
            let mut scene = scene();
            scene["entities"][0]["water"] = water;
            scene
        };
        let read = parse_scene(&with(json!({})).to_string()).unwrap();
        assert_eq!(parse_scene(&json!(read).to_string()).unwrap(), read);
        for (field, value) in [
            ("waves", json!(31)),
            ("direction", json!([0, 0])),
            ("flow", json!([0, 101])),
            ("clarity", json!(0)),
            ("foam", json!(1.5)),
        ] {
            let found = parse_scene(&with(json!({field: value})).to_string()).unwrap_err();
            let found: Vec<_> = found.iter().map(|it| (it.code, it.path.as_str())).collect();
            assert_eq!(found, [("bad_water", format!("entities[0].water.{field}").as_str())]);
        }
    }
}
