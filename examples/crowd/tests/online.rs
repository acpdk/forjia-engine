//! A server and some players over the real network of this computer. Each has only what is near.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

// The ones of `together`, for the program of this package.
#[path = "../../together/tests/common/mod.rs"]
mod common;

use common::{SCENE, answer, first_line, join, serve, start_with};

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

/// Ports that nobody has now.
fn free_ports<const N: usize>() -> [u16; N] {
    let sockets = [(); N].map(|()| std::net::UdpSocket::bind("127.0.0.1:0").unwrap());
    sockets.map(|socket| socket.local_addr().unwrap().port())
}

#[test]
fn several_servers_share_a_world_and_players_come_through_any() {
    let file = concat!(env!("CARGO_TARGET_TMPDIR"), "/world.json");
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
        let arguments = ["serve", SCENE, "--world", file, "--server", number, "--ticks", "300"];
        let mut server = start_with(&arguments, &[]);
        let (output, open) = first_line(&mut server);
        (server, output, open)
    };
    let servers: Vec<_> = ["0", "1", "2"].into_iter().map(serve).collect();
    let players = ["0", "1", "2", "3", "4", "5"];
    let mut players: Vec<_> = players
        .into_iter()
        .zip(servers.iter().cycle())
        .map(|(player, server)| {
            let mut open = server.2.clone();
            open["address"] = written["data"]["servers"][open["server"].as_u64().unwrap() as usize]
                ["address"]
                .clone();
            join(&open, SCENE, player)
        })
        .collect();
    let seen = players.iter_mut().map(|player| answer(player.0.stdout.take().unwrap()));
    let seen: Vec<_> = seen.collect();
    let served: Vec<_> = servers.into_iter().map(|(_program, output, _)| answer(output)).collect();
    std::fs::remove_file(file).unwrap();
    assert!(served.iter().all(|served| served["ok"] == true), "{served:?}");
    let numbers: std::collections::BTreeSet<_> =
        seen.iter().map(|player| player["data"]["player"].as_u64()).collect();
    assert_eq!(numbers.len(), 6, "{seen:?}");
    for player in &seen {
        let data = &player["data"];
        assert_eq!((&player["ok"], &data["ticks"]), (&true.into(), &240.into()), "{player}");
        assert_eq!(data["times_away"], 0, "{player}");
        assert!(data["most_servers_at_once"].as_u64().unwrap() > 1, "{player}");
        assert!(data["things"].as_u64().unwrap() > 10, "{player}");
    }
}
