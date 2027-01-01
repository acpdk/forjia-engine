//! The answers of the command line, as an agent reads them.
#![allow(clippy::disallowed_methods, clippy::unwrap_used)]

use std::process::Command;

use serde_json::{Value, json};

const SCENE: &str = "scenes/arena.json";
const WIN: &str = "inputs/win.json";

const BINDINGS: &str = "bindings.json";

/// SDL's driver without a screen makes the answers the same on every computer.
fn run(arguments: &[&str]) -> (i32, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_minimal"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("SDL_VIDEO_DRIVER", "none")
        .args(arguments)
        .output()
        .unwrap();
    (output.status.code().unwrap(), serde_json::from_slice(&output.stdout).unwrap())
}

#[test]
fn run_reports_the_ending_and_checks_the_expected_one() {
    let (code, answer) =
        run(&["run", SCENE, "--inputs", WIN, "--expect", "won", "--entity", "player"]);
    assert_eq!((code, &answer["ok"]), (0, &Value::Bool(true)));
    assert_eq!(answer["data"]["state"]["coins"], 3);
    assert!(answer["data"]["entities"]["player"]["position"].is_array());

    let (code, answer) = run(&["run", SCENE, "--inputs", WIN, "--expect", "lost"]);
    assert_eq!((code, &answer["ok"]), (1, &Value::Bool(false)));
    assert_eq!(answer["data"]["status"], "won");
}

#[test]
fn run_checks_in_every_tick_what_the_game_promises() {
    let play = |promises| run(&["run", SCENE, "--inputs", WIN, "--promises", promises]);
    let (code, answer) = play("promises.json");
    assert_eq!((code, &answer["warnings"]), (0, &json!([])), "{answer}");
    let kept = answer["data"]["promises"].as_object().unwrap();
    assert!(kept.values().all(|it| it["checked"].as_u64() > Some(300)), "{answer}");

    // The guard walks at 2 metres per second, and the first step is the first mistake.
    let slow = std::env::temp_dir().join(format!("forja-slow-{}.json", std::process::id()));
    let promises = r#"{"format": 1, "promises": {
        "guard_is_slow": {"entity": "guard", "value": "position", "changes": "never"}}}"#;
    std::fs::write(&slow, promises).unwrap();
    let (code, answer) = play(slow.to_str().unwrap());
    std::fs::remove_file(&slow).unwrap();
    assert_eq!((code, &answer["data"]["status"]), (1, &json!("won")), "{answer}");
    let first = &answer["data"]["promises"]["guard_is_slow"]["first"];
    assert_eq!((&first["tick"], &first["entity"]), (&json!(1), &json!("guard")));
    assert!(answer["next"].as_str().unwrap().contains("--tick 1"));

    assert_eq!(play(WIN).0, 2);
    assert_eq!(run(&["schema", "promises"]).0, 0);
}

#[test]
fn bad_input_exits_with_2_and_says_where() {
    let (code, answer) = run(&["check", WIN]);
    assert_eq!(code, 2);
    assert_eq!(answer["data"]["diagnostics"][0]["code"], "bad_shape");
    for arguments in [
        vec!["fly"],
        vec!["check", "missing.json"],
        vec!["run", SCENE, "--inputs", WIN, "--entity", "nobody"],
    ] {
        assert_eq!(run(&arguments).0, 2, "{arguments:?}");
    }
}

#[test]
fn check_verify_and_schema_answer_ok() {
    assert_eq!(run(&["check", SCENE, "--inputs", WIN]).0, 0);
    assert_eq!(run(&["check", SCENE, "--bindings", BINDINGS]).0, 0);
    assert_eq!(run(&["verify", SCENE, "--inputs", WIN]).0, 0);
    let (code, answer) = run(&["schema", "input"]);
    assert_eq!((code, &answer["data"]["actions"][0]), (0, &Value::from("left")));
}

#[test]
fn play_checks_its_files_and_says_when_there_is_no_screen() {
    assert_eq!(run(&["play", SCENE, "--bindings", WIN]).0, 2);
    let (code, answer) = run(&["play", SCENE, "--bindings", BINDINGS, "--ticks", "1"]);
    assert_eq!((code, &answer["ok"]), (3, &Value::Bool(false)), "{answer}");
    assert!(answer["next"].is_string());
}

#[test]
fn a_screen_system_without_windows_gives_an_answer() {
    let output = Command::new(env!("CARGO_BIN_EXE_minimal"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["play", SCENE, "--bindings", BINDINGS, "--ticks", "1"])
        .env("SDL_VIDEO_DRIVER", "dummy")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3), "{output:?}");
}

#[test]
fn devices_answers_without_a_screen() {
    let (code, answer) = run(&["devices"]);
    assert_eq!(code, 0);
    assert!(answer["data"]["devices"].is_array() && answer["data"]["moved"].is_object());
}

#[test]
fn capture_writes_a_picture_and_refuses_a_bad_size() {
    let picture = std::env::temp_dir().join(format!("forja-capture-{}.png", std::process::id()));
    let out = picture.to_str().unwrap();
    let capture = |width| {
        run(&["capture", SCENE, "--inputs", WIN, "--tick", "9999", "--out", out, "--width", width])
    };
    let (code, answer) = capture("320");
    assert_eq!((code, &answer["data"]["tick"]), (0, &Value::from(343)));
    let light = &answer["data"]["light"];
    assert!(light["white"].as_f64() < Some(0.5) && light["bright"][1].as_f64() > Some(0.0));
    assert_eq!(answer["warnings"].as_array().unwrap().len(), 1);
    assert!(std::fs::read(&picture).unwrap().starts_with(b"\x89PNG"));
    std::fs::remove_file(&picture).unwrap();
    assert_eq!(capture("0").0, 2);
    assert!(!picture.exists());
}

#[test]
fn motion_tells_what_fails_in_pictures_that_follow_each_other() {
    let picture = std::env::temp_dir().join(format!("forja-motion-{}.png", std::process::id()));
    let out = picture.to_str().unwrap();
    let motion = |tick: &str, out: &str| {
        let size = ["--width", "96", "--height", "64", "--pictures", "10"];
        let command =
            ["motion", SCENE, "--inputs", WIN, "--tick", tick, "--aside", "-1", "--out", out];
        run(&[&command[..], &size].concat())
    };
    let (code, answer) = motion("60", out);
    let data = &answer["data"];
    assert_eq!((code, &data["pictures"], &data["ticks"]), (0, &json!(10), &json!([60, 78])));
    for kind in ["flicker", "jump", "trail"] {
        assert!(data["levels_off"][kind].is_number(), "{answer}");
    }
    for fault in data["faults"].as_array().unwrap() {
        assert!(fault["levels"].as_f64() > Some(0.9) && fault["pixels"][3].is_u64(), "{fault}");
    }
    assert!(std::fs::read(&picture).unwrap().starts_with(b"\x89PNG"));
    std::fs::remove_file(&picture).unwrap();
    let (code, answer) = motion("9999", out);
    assert_eq!(code, 2, "the inputs end before: {answer}");
    assert_eq!(motion("60", "picture.txt").0, 2);
}

#[test]
fn a_capture_of_an_event_shows_its_result() {
    let (_, answer) = run(&["run", SCENE, "--inputs", WIN]);
    let events = answer["data"]["events"].as_array().unwrap();
    assert_eq!(events.last().unwrap()["tick"], answer["data"]["tick"]);
}

#[test]
fn capture_never_replaces_something_that_is_not_a_picture() {
    let before = std::fs::read(SCENE).unwrap();
    for out in [SCENE, "scenes", "/dev/null"] {
        let answer = run(&["capture", SCENE, "--inputs", WIN, "--tick", "1", "--out", out]);
        assert_eq!(answer.0, 2, "{out}");
    }
    assert_eq!(std::fs::read(SCENE).unwrap(), before);
}

#[cfg(target_os = "linux")]
#[test]
fn a_full_output_or_a_strange_path_does_not_panic() {
    use std::os::unix::ffi::OsStrExt;

    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_minimal"));
        command.current_dir(env!("CARGO_MANIFEST_DIR"));
        command
    };
    let full = std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
    let status = command().args(["schema", "scene"]).stdout(full).status().unwrap();
    assert_eq!(status.code(), Some(1));

    let directory = std::env::temp_dir().into_os_string().into_encoded_bytes();
    let name = format!("/forja-{}-", std::process::id());
    let path = [&directory[..], name.as_bytes(), b"\xff.png"].concat();
    let path = std::ffi::OsStr::from_bytes(&path);
    let capture = ["capture", SCENE, "--inputs", WIN, "--tick", "1", "--width", "16", "--out"];
    let output = command().args(capture).arg(path).output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn listen_saves_what_the_player_hears() {
    let folder = std::env::temp_dir().join(format!("forja-listen-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("win.wav");
    let out = file.to_str().unwrap();
    let (code, answer) =
        run(&["listen", SCENE, "--inputs", WIN, "--sounds", "sounds.json", "--out", out]);
    assert_eq!(code, 0, "{answer}");
    let data = &answer["data"];
    assert_eq!(data["mix"]["played"]["coin_collected"], 3);
    assert_eq!(data["events_without_sound"], serde_json::json!([]));
    assert!(answer["warnings"][0].as_str().unwrap().contains("player_caught"));
    let peak = data["peak_db"].as_f64().unwrap();
    assert!((-20.0..=-0.9).contains(&peak), "{peak}");
    // Two channels of four bytes for each frame, after a short header.
    let expected = data["seconds"].as_f64().unwrap() * 48_000.0 * 8.0;
    let length = std::fs::metadata(&file).unwrap().len() as f64;
    std::fs::remove_dir_all(&folder).unwrap();
    assert!((0.0..200.0).contains(&(length - expected)), "{length} {expected}");

    let arguments = ["listen", SCENE, "--inputs", WIN, "--sounds", "sounds.json", "--out", "a.png"];
    assert_eq!(run(&arguments).0, 2, "the output must be a .wav");
}

#[test]
fn check_opens_the_sounds() {
    assert_eq!(run(&["check", SCENE, "--sounds", "sounds.json"]).0, 0);
    let (code, answer) = run(&["check", SCENE, "--sounds", SCENE]);
    assert_eq!((code, &answer["data"]["diagnostics"][0]["code"]), (2, &"bad_shape".into()));
    assert_eq!(run(&["schema", "sounds"]).0, 0);
}

#[test]
fn check_describes_each_model_and_says_which_file_is_wrong() {
    let (code, answer) = run(&["check", SCENE]);
    let coin = &answer["data"]["models"]["coin"];
    assert_eq!((code, &coin["triangles"]), (0, &Value::from(124)));
    assert_eq!((&coin["textures"], &coin["largest_texture_side"]), (&1.into(), &64.into()));
    assert_eq!(coin["colors"].as_array().map(Vec::len), Some(1));

    let folder = std::env::temp_dir().join(format!("forja-models-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let scene = folder.join("scene.json");
    let text = include_str!("../scenes/arena.json");
    std::fs::write(&scene, text.replace("models/coin.glb", "missing.glb")).unwrap();
    let scene = scene.to_str().unwrap();
    let out = folder.join("out.png");
    let capture =
        ["capture", scene, "--inputs", WIN, "--tick", "1", "--out", out.to_str().unwrap()];
    let answers = [run(&["check", scene]), run(&capture)];
    // The rules never see the models, so the game still plays.
    let (played, _) = run(&["run", scene, "--inputs", WIN, "--expect", "won"]);
    std::fs::remove_dir_all(&folder).unwrap();
    for (code, answer) in answers {
        let found = &answer["data"]["diagnostics"][0];
        assert_eq!((code, &found["path"]), (2, &Value::from("models.coin")), "{answer}");
    }
    assert_eq!(played, 0);
}

#[test]
fn a_packed_game_starts_without_arguments_from_any_folder() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let folder = folder.join(format!("packed-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let program = folder.join(format!("game{}", std::env::consts::EXE_SUFFIX));
    // Linux refuses to start a program that is still open to be written, which a copy may be.
    std::fs::hard_link(env!("CARGO_BIN_EXE_minimal"), &program).unwrap();
    std::fs::copy(SCENE, folder.join("arena.json")).unwrap();
    std::fs::copy(WIN, folder.join("win.json")).unwrap();
    let open = |arguments: &[&str]| {
        let elsewhere = std::env::temp_dir();
        let output =
            Command::new(&program).current_dir(elsewhere).args(arguments).output().unwrap();
        (output.status.code(), String::from_utf8(output.stdout).unwrap())
    };
    let without_file = open(&[]);
    std::fs::write(folder.join("arguments.txt"), "run\narena.json\n--inputs\nwin.json\n").unwrap();
    let packed = open(&[]);
    let given = open(&["schema", "scene"]);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(without_file.0, Some(2), "{without_file:?}");
    assert_eq!(packed.0, Some(0), "{packed:?}");
    assert!(packed.1.contains("Won after"), "{packed:?}");
    assert!(given.1.contains("JSON Schema"), "{given:?}");
}

#[test]
fn run_shows_the_values_of_an_entity() {
    let scene = std::env::temp_dir().join(format!("forja-values-{}.json", std::process::id()));
    let mut arena: Value = serde_json::from_str(include_str!("../scenes/arena.json")).unwrap();
    let values = serde_json::json!({"health": 3, "locked": true, "key": "gold"});
    let player = arena["entities"].as_array_mut().unwrap();
    let player = player.iter_mut().find(|entity| entity["id"] == "player").unwrap();
    player["values"] = values;
    std::fs::write(&scene, arena.to_string()).unwrap();
    let (_, answer) = run(&["run", scene.to_str().unwrap(), "--inputs", WIN, "--entity", "player"]);
    std::fs::remove_file(&scene).unwrap();
    let shown = &answer["data"]["entities"]["player"]["values"];
    assert_eq!(*shown, serde_json::json!({"health": 3.0, "locked": true, "key": "gold"}));
}

#[test]
fn a_game_goes_on_from_a_file() {
    let folder = std::env::temp_dir().join(format!("forja-save-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = |file: &str| folder.join(file).to_str().unwrap().to_string();
    let (saved, rest) = (path("middle.json"), path("rest.json"));
    // What is left of `WIN` after tick 200.
    let log = r#"{"format": 1, "ticks": 1000, "spans": [
        {"from": 0, "to": 40, "actions": ["right"]}, {"from": 40, "to": 280, "actions": ["up"]}]}"#;
    std::fs::write(&rest, log).unwrap();

    let (code, answer) = run(&["save", SCENE, "--inputs", WIN, "--tick", "200", "--out", &saved]);
    assert_eq!((code, &answer["data"]["tick"]), (0, &200.into()), "{answer}");
    let whole = run(&["run", SCENE, "--inputs", WIN]).1;
    let (code, answer) =
        run(&["run", SCENE, "--from", &saved, "--inputs", &rest, "--expect", "won"]);
    assert_eq!(code, 0, "{answer}");
    for field in ["hash", "tick", "state", "events_total"] {
        assert_eq!(answer["data"][field], whole["data"][field], "{field}");
    }
    assert_eq!(run(&["verify", SCENE, "--from", &saved, "--inputs", &rest]).0, 0);

    let picture = |name: &str, tail: &[&str]| {
        let out = path(name);
        let command = ["capture", SCENE, "--tick", "300", "--width", "64", "--out", &out];
        assert_eq!(run(&[&command[..], tail].concat()).0, 0);
        std::fs::read(out).unwrap()
    };
    let from_saved = picture("from.png", &["--from", &saved, "--inputs", &rest]);
    assert_eq!(from_saved, picture("whole.png", &["--inputs", WIN]));

    let early = ["save", SCENE, "--tick", "100", "--out", &path("early.json")];
    let (code, answer) = run(&[&early[..], &["--from", &saved, "--inputs", &rest]].concat());
    assert_eq!(code, 2, "the saved game is past that tick: {answer}");
    assert_eq!(whole["warnings"], serde_json::json!([]));
    let late = ["run", SCENE, "--from", &saved, "--inputs", &rest];
    let warnings = &run(&late).1["warnings"];
    assert_eq!(*warnings, serde_json::json!(["1 earlier event(s) are not shown"]));

    let sound = ["listen", SCENE, "--sounds", "sounds.json", "--out", &path("rest.wav")];
    let (_, heard) = run(&[&sound[..], &["--from", &saved, "--inputs", &rest]].concat());
    let seconds = heard["data"]["seconds"].as_f64().unwrap();
    assert!((3.1..3.3).contains(&seconds), "143 ticks and 2 seconds: {seconds}");

    assert_eq!(run(&["save", SCENE, "--inputs", &rest, "--out", &rest]).0, 2);
    assert_eq!(std::fs::read_to_string(&rest).unwrap(), log, "it is still there");
    let (code, answer) = run(&["run", SCENE, "--from", WIN, "--inputs", &rest]);
    assert_eq!((code, &answer["data"]["diagnostics"][0]["code"]), (2, &"bad_shape".into()));
    std::fs::remove_dir_all(&folder).unwrap();
}

/// The arena, which leads to `deep`, the same with another background.
fn write_levels(folder: &std::path::Path) -> [String; 2] {
    let arena = std::fs::read_to_string(format!("{}/{SCENE}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let arena: Value = serde_json::from_str(&arena).unwrap();
    std::fs::create_dir_all(folder.join("models")).unwrap();
    let coin = format!("{}/scenes/models/coin.glb", env!("CARGO_MANIFEST_DIR"));
    std::fs::copy(coin, folder.join("models/coin.glb")).unwrap();
    let write = |name: &str, change: &dyn Fn(&mut Value)| {
        let mut scene = arena.clone();
        change(&mut scene);
        let path = folder.join(name);
        std::fs::write(&path, scene.to_string()).unwrap();
        path.to_str().unwrap().to_string()
    };
    let first = write("start.json", &|scene| scene["levels"] = serde_json::json!(["deep"]));
    let deep = write("deep.json", &|scene| {
        scene["background"] = serde_json::json!([0, 0.5, 0]);
        // A name that only the art of this level has.
        scene["models"] = serde_json::json!({"gem": "models/coin.glb"});
        for coin in scene["entities"].as_array_mut().unwrap().iter_mut().skip(3) {
            coin["model"] = "gem".into();
        }
    });
    [first, deep]
}

#[test]
fn a_game_goes_through_its_levels() {
    let folder = std::env::temp_dir().join(format!("forja-levels-{}", std::process::id()));
    let [first, deep] = write_levels(&folder);
    let path = |file: &str| folder.join(file).to_str().unwrap().to_string();
    let (code, answer) = run(&["check", &first, "--bindings", BINDINGS]);
    assert_eq!((code, &answer["data"]["levels"]), (0, &serde_json::json!(["deep"])), "{answer}");

    let play = ["run", &first, "--inputs", WIN];
    let (code, answer) = run(&play);
    assert_eq!(code, 0, "{answer}");
    assert_eq!(
        (&answer["data"]["level"], &answer["data"]["status"]),
        (&"deep".into(), &"playing".into())
    );
    let entered = answer["data"]["events"].as_array().unwrap().iter();
    let entered: Vec<_> = entered.filter(|event| event["kind"] == "level_entered").collect();
    assert_eq!((entered.len(), &entered[0]["tick"]), (1, &343.into()));
    assert_eq!(run(&["verify", &first, "--inputs", WIN]).0, 0);

    // The picture right after the change is that of the other level at its start.
    let picture = |scene: &str, tick: &str| {
        let out = path("out.png");
        let command =
            ["capture", scene, "--inputs", WIN, "--tick", tick, "--width", "64", "--out", &out];
        let (code, answer) = run(&command);
        assert_eq!(code, 0, "{answer}");
        std::fs::read(out).unwrap()
    };
    assert_eq!(picture(&first, "343"), picture(&deep, "0"));

    let before = std::fs::read_to_string(&deep).unwrap();
    assert_eq!(run(&["save", &first, "--inputs", WIN, "--out", &deep]).0, 2);
    assert_eq!(std::fs::read_to_string(&deep).unwrap(), before, "a save never replaces a level");

    std::fs::write(&deep, "{}").unwrap();
    let (code, answer) = run(&play);
    assert_eq!(code, 2);
    assert!(answer["summary"].as_str().unwrap().contains("deep.json"), "{answer}");
    std::fs::remove_dir_all(&folder).unwrap();
}
