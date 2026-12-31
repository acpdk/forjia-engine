//! Three programs over the real network of this computer: a server and two players.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};

use serde_json::Value;

const SCENE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/scene.json");
const INPUTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/inputs.json");

/// Stops with the test, also when it fails.
struct Program(Child);

impl Drop for Program {
    fn drop(&mut self) {
        // It has usually ended by itself.
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(arguments: &[&str]) -> Program {
    let mut command = Command::new(env!("CARGO_BIN_EXE_together"));
    Program(command.args(arguments).stdout(Stdio::piped()).spawn().unwrap())
}

fn serve(arguments: &[&str]) -> (Program, impl Read, Value) {
    let mut server = start(&[&["serve", SCENE, "--address", "127.0.0.1:0"], arguments].concat());
    let mut output = BufReader::new(server.0.stdout.take().unwrap());
    let mut open = String::new();
    output.read_line(&mut open).unwrap();
    let open = serde_json::from_str(&open).unwrap();
    (server, output, open)
}

fn join(server: &Value, scene: &str, player: &str) -> Program {
    let [address, fingerprint] = ["address", "fingerprint"].map(|it| server[it].as_str().unwrap());
    let common = ["join", address, scene, "--fingerprint", fingerprint];
    start(&[&common[..], &["--inputs", INPUTS, "--player", player]].concat())
}

fn answer(mut from: impl Read) -> Value {
    let mut text = String::new();
    from.read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn a_game_is_served_and_everybody_who_joins_plays_the_same() {
    let (_program, output, server) = serve(&["--players", "2", "--ticks", "480"]);
    let players = ["0", "1"].map(|player| join(&server, SCENE, player));
    let seen = players.map(|mut player| answer(player.0.stdout.take().unwrap()));
    let served = answer(output);
    assert_eq!((&served["ok"], &served["data"]["tick"]), (&true.into(), &480.into()), "{served}");
    for player in &seen {
        assert_eq!(player["ok"], true, "{player}");
        assert_eq!(player["data"]["hash"], served["data"]["hash"], "{player}");
        assert_eq!(player["data"]["ticks"], 480);
    }
    assert_ne!(seen[0]["data"]["player"], seen[1]["data"]["player"]);
}

#[test]
fn who_has_another_scene_is_told_so_and_who_finds_no_server_too() {
    let (_program, _output, mut server) = serve(&["--ticks", "1"]);
    let scene = std::fs::read_to_string(SCENE).unwrap().replacen("\"seed\": 1", "\"seed\": 2", 1);
    let other = concat!(env!("CARGO_TARGET_TMPDIR"), "/other_scene.json");
    std::fs::write(other, scene).unwrap();
    let refused = answer(join(&server, other, "0").0.stdout.take().unwrap());
    assert_eq!(refused["summary"], "the server has other rules or another scene");
    server["fingerprint"] = "0".repeat(64).into();
    let unknown = answer(join(&server, SCENE, "0").0.stdout.take().unwrap());
    assert_eq!(unknown["ok"], false);
}
