//! The game in a real window. `scripts/ci.sh` runs it on a virtual screen, with `xdotool` as the
//! player.
#![cfg(target_os = "linux")]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const FIND_WINDOW: [&str; 5] = ["search", "--sync", "--onlyvisible", "--name", "^minimal$"];
const HALF_A_SECOND: Duration = Duration::from_millis(500);
/// Two games at once would get each other's keys.
static SCREEN: Mutex<()> = Mutex::new(());

/// `speakers` is `dummy` for ones that only keep time, or a name that does not exist for none.
fn play(speakers: &str, extra: &[&str]) -> Child {
    play_scene("scenes/arena.json", speakers, extra)
}

fn play_scene(scene: &str, speakers: &str, extra: &[&str]) -> Child {
    let game = start(scene, speakers, extra);
    xdotool(&[&FIND_WINDOW[..], &["windowfocus", "--sync"]].concat());
    game
}

fn start(scene: &str, speakers: &str, extra: &[&str]) -> Child {
    Command::new(env!("CARGO_BIN_EXE_minimal"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["play", scene, "--bindings", "bindings.json", "--sounds", "sounds.json"])
        .args(["--width", "320", "--height", "180"])
        .args(extra)
        .env("SDL_VIDEO_DRIVER", "x11")
        .env("SDL_AUDIO_DRIVER", speakers)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

fn xdotool(arguments: &[&str]) {
    assert!(Command::new("xdotool").args(arguments).status().unwrap().success(), "{arguments:?}");
}

fn answer_of(game: Child) -> Value {
    let output = game.wait_with_output().unwrap();
    let answer = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(0), "{answer}");
    answer
}

#[test]
#[ignore = "needs a screen and xdotool; scripts/ci.sh runs it"]
fn a_person_plays_with_the_keyboard_and_leaves_with_escape_or_a_signal() {
    let _alone = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    // Two seconds to the right reach the first coin; without the key nothing is collected.
    let game = play("dummy", &["--ticks", "480"]);
    xdotool(&["keydown", "d"]);
    thread::sleep(4 * HALF_A_SECOND);
    xdotool(&["keyup", "d"]);
    let answer = answer_of(game);
    assert_eq!(answer["data"]["events"][0]["kind"], "coin_collected", "{answer}");
    assert!(answer["data"]["frames_shown"].as_u64().unwrap() > 0);
    let pictures = &answer["data"]["pictures"];
    assert!(pictures["per_second"].as_f64().unwrap() > 1.0, "{answer}");
    for time in ["between_ms", "draw_ms", "input_to_picture_ms"] {
        assert!(pictures[time]["middle"].as_f64().unwrap() > 0.0, "{time}: {answer}");
    }
    let presses = &pictures["presses"];
    assert!(presses["count"].as_u64().unwrap() > 0, "the key was pressed: {answer}");
    let stages = ["to_read_ms", "to_drawing_ms", "to_picture_ms", "to_screen_ms"];
    let stages = stages.map(|stage| presses[stage]["longest"].as_f64().unwrap());
    assert!(stages.is_sorted() && stages[2] > 0.0, "{answer}");
    assert!(answer["data"]["rules_ms"]["longest"].as_f64().unwrap() > 0.0, "{answer}");
    let sound = &answer["data"]["sound"];
    assert_eq!(sound["output"]["buffer_frames"], 128, "{answer}");
    assert_eq!(sound["mix"]["played"]["coin_collected"], answer["data"]["events_total"]);
    assert!(sound["slowest_mix_ms"].as_f64().unwrap() > 0.0, "the speakers asked for sound");

    let game = play("none", &[]);
    thread::sleep(HALF_A_SECOND);
    xdotool(&["key", "Escape"]);
    let answer = answer_of(game);
    assert_eq!(answer["data"]["status"], "playing", "a game without speakers goes on");
    assert!(answer["warnings"][0].as_str().unwrap().contains("no sound"), "{answer}");

    // Hidden for two seconds in the middle of 240 ticks, which otherwise last two.
    let started = Instant::now();
    let game = play("dummy", &["--ticks", "240"]);
    xdotool(&["search", "--name", "^minimal$", "windowunmap", "--sync"]);
    thread::sleep(4 * HALF_A_SECOND);
    xdotool(&["search", "--name", "^minimal$", "windowmap", "--sync"]);
    let answer = answer_of(game);
    assert_eq!((&answer["data"]["pauses"], &answer["data"]["tick"]), (&1.into(), &240.into()));
    assert!(started.elapsed() > 7 * HALF_A_SECOND, "a hidden game does not go on");

    // The system can also end a game that is hidden.
    let game = play("dummy", &[]);
    xdotool(&["search", "--name", "^minimal$", "windowunmap", "--sync"]);
    thread::sleep(HALF_A_SECOND);
    let asked = Command::new("kill").args(["-TERM", &game.id().to_string()]).status().unwrap();
    assert!(asked.success());
    assert_eq!(answer_of(game)["data"]["status"], "playing");

    goes_to_another_level();
}

#[test]
#[ignore = "needs a screen and xdotool; scripts/ci.sh runs it"]
fn another_program_directs_a_play_and_its_input_log_plays_the_same() {
    let _alone = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let inputs = std::env::temp_dir().join(format!("forja-orders-{}.json", std::process::id()));
    let inputs = inputs.to_str().unwrap();
    let mut game = start("scenes/arena.json", "dummy", &["--orders", "--save-inputs", inputs]);
    let mut orders = game.stdin.take().unwrap();
    let mut lines = BufReader::new(game.stdout.take().unwrap()).lines();
    let mut next = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
    let mut order = |order: Value| writeln!(orders, "{order}").unwrap();
    let scene = "scenes/arena.json";
    let begun =
        json!({"tick": 0, "status": "playing", "level": null, "scene": scene, "paused": false});
    assert_eq!(next(), begun);
    xdotool(&[&FIND_WINDOW[..], &["windowfocus", "--sync"]].concat());
    xdotool(&["keydown", "d"]);
    thread::sleep(4 * HALF_A_SECOND);

    order(json!({"order": "pause"}));
    let paused = next();
    let tick = paused["tick"].as_u64().unwrap();
    assert!(tick > 60 && paused["paused"] == true, "{paused}");
    thread::sleep(HALF_A_SECOND);
    order(json!({"order": "step", "ticks": 3}));
    let stepped = next();
    assert_eq!((&stepped["tick"], &stepped["paused"]), (&json!(tick + 3), &json!(true)));
    order(json!({"order": "fly"}));
    assert!(next()["error"].as_str().unwrap().contains("fly"));
    // A hidden game also takes orders.
    xdotool(&["search", "--name", "^minimal$", "windowunmap", "--sync"]);
    order(json!({"order": "step"}));
    assert_eq!(next()["tick"], tick + 4);
    xdotool(&["search", "--name", "^minimal$", "windowmap", "--sync"]);
    order(json!({"order": "resume"}));
    assert_eq!(next()["tick"], tick + 4);
    thread::sleep(HALF_A_SECOND);
    xdotool(&["keyup", "d"]);
    // Who goes away without saying so closes the game too.
    drop(orders);
    let answer = next();
    assert!(game.wait().unwrap().success(), "{answer}");
    assert!(answer["data"]["tick"].as_u64().unwrap() > tick + 4, "{answer}");
    assert_eq!(answer["data"]["inputs"], inputs);
    assert_eq!(answer["data"]["saved_ticks"], answer["data"]["tick"]);
    assert!(answer["data"]["events_total"].as_u64().unwrap() > 0, "a coin was reached: {answer}");

    let run = Command::new(env!("CARGO_BIN_EXE_minimal"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["run", "scenes/arena.json", "--inputs", inputs])
        .output()
        .unwrap();
    let run: Value = serde_json::from_slice(&run.stdout).unwrap();
    for same in ["hash", "tick", "events_total"] {
        assert_eq!(run["data"][same], answer["data"][same], "{same}: {run}");
    }
    std::fs::remove_file(inputs).unwrap();
}

#[test]
#[ignore = "needs a screen and xdotool; scripts/ci.sh runs it"]
fn a_click_on_a_paused_game_says_what_is_there() {
    let _alone = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let mut game = start("scenes/arena.json", "dummy", &["--orders"]);
    let mut orders = game.stdin.take().unwrap();
    let mut lines = BufReader::new(game.stdout.take().unwrap()).lines();
    let mut next = || serde_json::from_str::<Value>(&lines.next().unwrap().unwrap()).unwrap();
    let mut order = |order: Value| writeln!(orders, "{order}").unwrap();
    let click = |x: &str, y: &str| {
        let move_there = ["mousemove", "--window", "%1", x, y, "click", "1"];
        xdotool(&[&FIND_WINDOW[..], &move_there].concat());
    };
    next();
    // While it is played, a click is only a control.
    click("94", "135");
    thread::sleep(HALF_A_SECOND);
    order(json!({"order": "pause"}));
    let paused = next();
    assert_eq!((&paused["paused"], &paused["pointed"]), (&json!(true), &Value::Null));
    thread::sleep(HALF_A_SECOND);
    for (x, y, thing) in [("94", "135", "player"), ("160", "135", "coin_1")] {
        click(x, y);
        let told = next();
        assert_eq!(told["pointed"][0]["entity"], thing, "{told}");
        assert_eq!(told["pointed"][1]["entity"], "floor", "{told}");
        assert_eq!((&told["tick"], &told["paused"]), (&paused["tick"], &json!(true)));
        assert_eq!(told["scene"], "scenes/arena.json");
    }
    click("2", "2");
    assert_eq!(next()["pointed"], json!([]), "there is nothing in the corner");
    order(json!({"order": "close"}));
    assert_eq!(next()["ok"], true);
    assert!(game.wait().unwrap().success());
}

#[test]
#[ignore = "needs a screen and xdotool; scripts/ci.sh runs it"]
fn what_led_to_a_level_that_cannot_be_drawn_is_saved() {
    let _alone = SCREEN.lock().unwrap_or_else(PoisonError::into_inner);
    let (folder, path) = level_before_the_arena("broken");
    std::fs::write(folder.join("models/coin.glb"), "no model").unwrap();
    let inputs = folder.join("played.json");
    let inputs = inputs.to_str().unwrap();
    let game = play_scene(path.to_str().unwrap(), "dummy", &["--save-inputs", inputs]);
    xdotool(&["keydown", "d"]);
    thread::sleep(4 * HALF_A_SECOND);
    xdotool(&["keyup", "d"]);
    let answer: Value = serde_json::from_slice(&game.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(answer["data"]["inputs"], inputs, "{answer}");
    let saved: Value = serde_json::from_slice(&std::fs::read(inputs).unwrap()).unwrap();
    assert_eq!(saved["ticks"], answer["data"]["saved_ticks"]);
    assert!(saved["ticks"].as_u64().unwrap() > 60, "{saved}");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// A folder of its own with a level whose only coin leads to the arena.
fn level_before_the_arena(name: &str) -> (PathBuf, PathBuf) {
    let folder = std::env::temp_dir().join(format!("forja-{name}-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("models")).unwrap();
    let scenes = concat!(env!("CARGO_MANIFEST_DIR"), "/scenes");
    for file in ["arena.json", "models/coin.glb"] {
        std::fs::copy(format!("{scenes}/{file}"), folder.join(file)).unwrap();
    }
    let arena = std::fs::read(folder.join("arena.json")).unwrap();
    let mut start: Value = serde_json::from_slice(&arena).unwrap();
    start["levels"] = serde_json::json!(["arena"]);
    start["models"] = serde_json::json!({});
    let entities = start["entities"].as_array_mut().unwrap();
    entities.truncate(4);
    entities[3]["model"] = Value::Null;
    let path = folder.join("start.json");
    std::fs::write(&path, start.to_string()).unwrap();
    (folder, path)
}

/// The first coin is the last one of a level that leads to the arena.
fn goes_to_another_level() {
    let (folder, path) = level_before_the_arena("window");
    let game = play_scene(path.to_str().unwrap(), "dummy", &["--ticks", "480"]);
    xdotool(&["keydown", "d"]);
    thread::sleep(4 * HALF_A_SECOND);
    xdotool(&["keyup", "d"]);
    let answer = answer_of(game);
    assert_eq!(answer["data"]["level"], "arena", "{answer}");
    assert_eq!(answer["data"]["events"][1]["kind"], "level_entered");
    std::fs::remove_dir_all(&folder).unwrap();
}
