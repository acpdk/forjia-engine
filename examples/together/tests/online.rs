//! Three programs over the real network of this computer: a server and two players.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod common;

use common::{SCENE, answer, join, serve};

const PROGRAM: &str = env!("CARGO_BIN_EXE_together");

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
fn who_comes_when_the_game_has_begun_plays_it_as_it_is() {
    let (_program, output, server) = serve(&["--players", "1", "--ticks", "480"]);
    let first = join(&server, SCENE, "0");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let players = [first, join(&server, SCENE, "1")];
    let seen = players.map(|mut player| answer(player.0.stdout.take().unwrap()));
    let served = answer(output);
    for player in &seen {
        assert_eq!(player["data"]["hash"], served["data"]["hash"], "{player}");
        assert_eq!(player["data"]["ticks"], 480);
    }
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
