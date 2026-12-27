//! The answers of the command line, as an agent reads them.
#![allow(clippy::unwrap_used)]

use std::process::Command;

use serde_json::Value;

const SCENE: &str = "scenes/arena.json";
const WIN: &str = "inputs/win.json";

fn run(arguments: &[&str]) -> (i32, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_minimal"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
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
    assert_eq!(run(&["verify", SCENE, "--inputs", WIN]).0, 0);
    let (code, answer) = run(&["schema", "input"]);
    assert_eq!((code, &answer["data"]["actions"][0]), (0, &Value::from("left")));
}

#[test]
fn capture_writes_a_picture_and_refuses_a_bad_size() {
    let picture = std::env::temp_dir().join(format!("forja-capture-{}.png", std::process::id()));
    let out = picture.to_str().unwrap();
    let capture = |width| {
        run(&["capture", SCENE, "--inputs", WIN, "--tick", "999", "--out", out, "--width", width])
    };
    let (code, answer) = capture("320");
    assert_eq!((code, &answer["data"]["tick"]), (0, &Value::from(172)));
    assert_eq!(answer["warnings"].as_array().unwrap().len(), 1);
    assert!(std::fs::read(&picture).unwrap().starts_with(b"\x89PNG"));
    std::fs::remove_file(&picture).unwrap();
    assert_eq!(capture("0").0, 2);
    assert!(!picture.exists());
}
