use serde::de::DeserializeOwned;

use crate::diagnostic::limit;
use crate::{Bindings, Controls, Diagnostic, InputLog, Scene, Sounds};

/// Largest file the engine reads, in bytes.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Reads and validates a scene.
///
/// # Errors
/// The first [`MAX_DIAGNOSTICS`](crate::MAX_DIAGNOSTICS) mistakes, or only the first one when the
/// text does not have the shape of a scene.
pub fn parse_scene(text: &str) -> Result<Scene, Vec<Diagnostic>> {
    let scene: Scene = parse(text, "scene")?;
    fail_on_any(scene.validate()).map(|()| scene)
}

/// Reads an input log and validates it against the controls the game understands.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_input_log(text: &str, controls: &Controls) -> Result<InputLog, Vec<Diagnostic>> {
    let log: InputLog = parse(text, "input")?;
    fail_on_any(log.validate(controls)).map(|()| log)
}

/// Reads control bindings and validates them against the controls the game understands.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_bindings(text: &str, controls: &Controls) -> Result<Bindings, Vec<Diagnostic>> {
    let bindings: Bindings = parse(text, "bindings")?;
    fail_on_any(bindings.validate(controls)).map(|()| bindings)
}

/// Reads the sounds of a game. It does not open the audio files.
///
/// # Errors
/// As [`parse_scene`].
pub fn parse_sounds(text: &str) -> Result<Sounds, Vec<Diagnostic>> {
    let sounds: Sounds = parse(text, "sounds")?;
    fail_on_any(sounds.validate()).map(|()| sounds)
}

fn fail_on_any(mut found: Vec<Diagnostic>) -> Result<(), Vec<Diagnostic>> {
    limit(&mut found);
    if found.is_empty() { Ok(()) } else { Err(found) }
}

fn parse<T: DeserializeOwned>(text: &str, schema: &str) -> Result<T, Vec<Diagnostic>> {
    let mut json = serde_json::Deserializer::from_str(text);
    let value = serde_path_to_error::deserialize(&mut json).map_err(|error| {
        let path = error.path().to_string();
        vec![bad_shape(path, error.inner(), schema)]
    })?;
    json.end().map_err(|error| vec![bad_shape(".".into(), &error, schema)])?;
    Ok(value)
}

fn bad_shape(path: String, error: &serde_json::Error, schema: &str) -> Diagnostic {
    Diagnostic::new(
        "bad_shape",
        path,
        error.to_string(),
        format!("Compare it with the output of the `schema {schema}` command."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{InputSpan, MAX_CONTROLS, MAX_DIAGNOSTICS, MAX_ENTITIES, MAX_MODELS, MAX_TICKS};
    use serde_json::{Value, json};

    fn scene() -> Value {
        json!({
            "format": 1, "seed": 7, "background": [0, 0, 0],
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
    fn says_where_each_mistake_is() {
        let cases = [
            ("/format", json!(2), "unknown_format", "format"),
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
            ("/entities/0/position", json!([1e300, 0, 0]), "out_of_range", "entities[0].position"),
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
        let log = |ticks| InputLog { format: 1, ticks, spans: Vec::new() };
        assert_eq!(log(MAX_TICKS).check_work(&scene), None);
        scene.entities = vec![scene.entities[0].clone(); MAX_ENTITIES];
        assert_eq!(log(10_000).check_work(&scene), None);
        assert_eq!(log(10_001).check_work(&scene).unwrap().code, "too_much_work");
    }

    fn controls() -> Controls {
        Controls { actions: vec!["jump"], axes: vec!["steer"] }
    }

    fn span(from: u64, to: u64, action: &str, axes: &[(&str, f32)]) -> InputSpan {
        let axes = axes.iter().map(|(name, value)| (name.to_string(), *value)).collect();
        InputSpan { from, to, actions: [action.to_string()].into(), axes }
    }

    fn log(ticks: u64, spans: Vec<InputSpan>) -> InputLog {
        InputLog { format: 1, ticks, spans }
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
        assert_eq!(codes(log(5, vec![span(0, 1, "jump", &[]); 1_001])), ["too_many_spans"]);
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
}
