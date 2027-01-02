//! A server and some players over the real network of this computer. Each has only what is near.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

// The ones of `together`, for the program of this package.
#[path = "../../together/tests/common/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::io::Read;
use std::ops::Range;
use std::sync::Mutex;
use std::time::Duration;

use common::{Program, SCENE, answer, first_line, join, serve, start_with};
use serde_json::Value;

const PROGRAM: &str = env!("CARGO_BIN_EXE_crowd");

#[test]
fn players_far_apart_play_in_one_server_and_come_when_they_want() {
    let (_program, output, server) = serve(&["--players", "3", "--ticks", "240"]);
    let mut players: Vec<_> = ["0", "1", "2"].map(|player| join(&server, SCENE, player)).into();
    std::thread::sleep(Duration::from_secs(2));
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

/// Ports that nobody has now, and that no system gives to a program that asks for any: another test
/// could take one of those before its server opens it.
fn free_ports<const N: usize>() -> [u16; N] {
    static PORTS: Mutex<Range<u16>> = Mutex::new(20_000..30_000);
    let is_free = |port: &u16| std::net::UdpSocket::bind(("127.0.0.1", *port)).is_ok();
    let mut ports = PORTS.lock().unwrap();
    [(); N].map(|()| ports.find(is_free).unwrap())
}

/// Three servers that share the world, which `file` says, and play so many `ticks`.
fn serve_world(file: &str, ticks: &str) -> Vec<(Program, impl Read, Value)> {
    // The players appear in a row, 13 m from each other, around the borders.
    let places = free_ports::<3>().into_iter().zip([-155, -125, -95]);
    let places: Vec<_> = places.map(|(port, x)| format!("127.0.0.1:{port}={x},0,-143")).collect();
    let places = places.iter().flat_map(|place| ["--server", place]);
    let arguments: Vec<&str> = ["world", "--out", file].into_iter().chain(places).collect();
    let written = answer(start_with(&arguments, &[]).0.stdout.take().unwrap());
    assert_eq!(written["ok"], true, "{written}");
    #[cfg(unix)]
    {
        let permissions = std::fs::metadata(file).unwrap().permissions();
        let mode = std::os::unix::fs::PermissionsExt::mode(&permissions);
        assert_eq!(mode & 0o077, 0, "others may read its secrets");
    }

    let serve = |number: &str| {
        let arguments = ["serve", SCENE, "--world", file, "--server", number, "--ticks", ticks];
        let mut server = start_with(&arguments, &[]);
        let (output, mut open) = first_line(&mut server);
        let place = open["server"].as_u64().unwrap_or_else(|| panic!("it did not open: {open}"));
        open["address"] = written["data"]["servers"][place as usize]["address"].clone();
        (server, output, open)
    };
    ["0", "1", "2"].into_iter().map(serve).collect()
}

/// Six players, two through each server.
fn join_world(servers: &[(Program, impl Read, Value)]) -> Vec<Program> {
    let players = ["0", "1", "2", "3", "4", "5"].into_iter().zip(servers.iter().cycle());
    players.map(|(player, (_, _, open))| join(open, SCENE, player)).collect()
}

/// What each player says at the end, when all have another place.
fn seen_by(players: &mut [Program]) -> Vec<Value> {
    let seen = players.iter_mut().map(|player| answer(player.0.stdout.take().unwrap()));
    let seen: Vec<_> = seen.collect();
    let numbers: BTreeSet<_> =
        seen.iter().map(|player| player["data"]["player"].as_u64()).collect();
    assert_eq!(numbers.len(), 6, "{seen:?}");
    for player in &seen {
        let data = &player["data"];
        assert_eq!(player["ok"], true, "{player}");
        // The servers go on for longer, so a busy computer may tell of more than one tick at once.
        assert!((240..=300).contains(&data["ticks"].as_u64().unwrap()), "{player}");
        assert!(data["most_servers_at_once"].as_u64().unwrap() > 1, "{player}");
        assert!(data["things"].as_u64().unwrap() > 10, "{player}");
    }
    seen
}

#[test]
fn several_servers_share_a_world_and_players_come_through_any() {
    let file = concat!(env!("CARGO_TARGET_TMPDIR"), "/world.json");
    let servers = serve_world(file, "300");
    let seen = seen_by(&mut join_world(&servers));
    let served: Vec<_> = servers.into_iter().map(|(_program, output, _)| answer(output)).collect();
    std::fs::remove_file(file).unwrap();
    assert!(served.iter().all(|served| served["ok"] == true), "{served:?}");
    assert!(seen.iter().all(|player| player["data"]["times_away"] == 0), "{seen:?}");
}

#[test]
fn players_go_on_in_the_other_servers_when_one_stops() {
    let file = concat!(env!("CARGO_TARGET_TMPDIR"), "/world_that_loses_one.json");
    let mut servers = serve_world(file, "300");
    let mut players = join_world(&servers);
    std::thread::sleep(Duration::from_secs(3));
    // The one in the middle, all at once.
    drop(servers.remove(1));
    seen_by(&mut players);
    let served: Vec<_> = servers.into_iter().map(|(_program, output, _)| answer(output)).collect();
    std::fs::remove_file(file).unwrap();
    assert!(served.iter().all(|served| served["ok"] == true), "{served:?}");
}
