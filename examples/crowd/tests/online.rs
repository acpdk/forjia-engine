//! A server and some players over the real network of this computer. Each has only what is near.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

// The ones of `together`, for the program of this package.
#[path = "../../together/tests/common/mod.rs"]
mod common;

use common::{SCENE, answer, join, serve};

const PROGRAM: &str = env!("CARGO_BIN_EXE_crowd");

#[test]
fn players_far_apart_play_in_one_server_and_come_when_they_want() {
    let (_program, output, server) = serve(&["--players", "3", "--ticks", "240"]);
    let mut players: Vec<_> = ["0", "1", "2"].map(|player| join(&server, SCENE, player)).into();
    std::thread::sleep(std::time::Duration::from_secs(2));
    players.push(join(&server, SCENE, "3"));
    let seen = players.iter_mut().map(|player| answer(player.0.stdout.take().unwrap()));
    let seen: Vec<_> = seen.collect();
    let served = answer(output);
    assert_eq!(served["ok"], true, "{served}");
    for player in &seen {
        let data = &player["data"];
        assert_eq!((&player["ok"], &data["ticks"]), (&true.into(), &240.into()), "{player}");
        assert!(data["hash"].is_null(), "nobody has the whole game: {player}");
        let things = data["things"].as_u64().unwrap();
        assert!((10..200).contains(&things), "{things} things of more than 600");
    }
}
