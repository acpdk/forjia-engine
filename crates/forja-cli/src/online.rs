//! Serves a game to those who play it from other places, and joins one without a window. These commands read the
//! clock: the network is not a part of the rules.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::net::SocketAddr;
use std::thread;
use std::time::Duration;

use clap::Args;
use forja_connect::{Door, Event, Identity, Line, Problem, State};
use forja_core::Game;
use forja_net::{Guest, Host, Key};
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::levels::LevelFiles;
use crate::report::{describe, status_name};
use crate::save::SavedGame;
use crate::times::Clock;

/// Packets are looked at this often. When one arrived is measured with this error.
const TURN: Duration = Duration::from_micros(500);
/// How often something is sent while no tick is due.
const IDLE_TURN: Duration = Duration::from_millis(50);
/// How long the server waits at the end for everybody to know it.
const FAREWELL: Duration = Duration::from_secs(2);
/// A game that nobody plays goes on for this long, as anybody may still come back.
const ALONE: Duration = Duration::from_secs(30);
/// How long somebody who lost the connection tries to come back.
const PATIENCE: Duration = Duration::from_secs(30);
/// Connections besides those of the players, for who is told that there is no place.
const SPARE_CONNECTIONS: usize = 8;

#[derive(Args)]
pub(crate) struct ServeOptions {
    scene: String,
    /// Address and UDP port of this computer to listen at. With port 0, the system chooses one
    #[arg(long, default_value = "0.0.0.0:4433")]
    address: SocketAddr,
    /// The game begins when so many are in; all that the game can have unless said otherwise
    #[arg(long)]
    players: Option<usize>,
    /// End after this many ticks, if the rules did not end the game before
    #[arg(long)]
    ticks: Option<u64>,
}

#[derive(Args)]
pub(crate) struct JoinOptions {
    /// Where the server is, such as `203.0.113.7:4433`
    address: String,
    scene: String,
    /// The one that `serve` wrote. Without it, this computer has to trust the certificate of the server
    #[arg(long)]
    fingerprint: Option<String>,
    /// What this player does: the spans of `--player`
    #[arg(long)]
    inputs: String,
    /// Whose spans of the input log are played. The server gives the place in the game
    #[arg(long, default_value_t = 0)]
    player: usize,
}

/// Plays the game that counts until it ends. Before, it writes where it is in a line of its own.
pub(crate) fn serve<G: Game>(game: &G, options: &ServeOptions) -> Result<Envelope, Envelope> {
    let players = options.players.unwrap_or(G::PLAYERS);
    if !(1..=G::PLAYERS).contains(&players) {
        let summary = format!("--players must be from 1 to {}", G::PLAYERS);
        return Err(Envelope::bad_input(summary, Value::Null)
            .with_next("`Game::PLAYERS` says how many players the game can have."));
    }
    let levels = LevelFiles::read(game, &options.scene)?;
    let mut host = Host::new(game, levels.levels(), players)?;
    let identity = Identity::new(&["localhost"]).map_err(|problem| no_network(&problem))?;
    let places = G::PLAYERS.saturating_add(SPARE_CONNECTIONS);
    let mut door =
        Door::open(options.address, &identity, places).map_err(|problem| no_network(&problem))?;
    let open =
        json!({"address": door.address(), "fingerprint": door.fingerprint(), "players": players});
    crate::print(&open.to_string(), 0);

    let clock = Clock::start();
    let (mut sent_at, mut seen_at, mut ended_at) = (Duration::ZERO, Duration::ZERO, None);
    loop {
        let now = clock.now();
        while let Some(event) = door.news() {
            match event {
                Event::Came(visitor) => host.came(visitor, now),
                Event::Went(visitor) => host.went(visitor),
                // Who sends what is not of this game only wastes their own time.
                Event::Said(visitor, packet) => {
                    let _ignored = host.receive(visitor, &packet, now).ok();
                }
            }
        }
        host.overstayed(now).for_each(|visitor| door.put_out(visitor));
        if host.server().is_none() || host.present().next().is_some() {
            seen_at = now;
        }
        let mut is_time = now.saturating_sub(sent_at) >= IDLE_TURN;
        while host.next_at().is_some_and(|due| due <= now) {
            host.play(now)?;
            is_time = true;
            let ticks = host.server().map_or(0, |server| server.ticks());
            if options.ticks.is_some_and(|most| ticks >= most) {
                host.end();
            }
        }
        if now.saturating_sub(seen_at) > ALONE {
            host.end();
        }
        if is_time {
            sent_at = now;
            host.packets().into_iter().for_each(|(to, packet)| door.send(to, &packet));
        }
        if host.is_over() {
            let ended_at = *ended_at.get_or_insert(now);
            if host.everybody_knows() || now.saturating_sub(ended_at) > FAREWELL {
                break;
            }
        }
        thread::sleep(TURN);
    }

    let Some(server) = host.server() else {
        return Err(Envelope::check_failed("the game never began", Value::Null));
    };
    let (game, status) = (server.game(), server.game().status());
    let mut data = describe(game.world(), status, &game.forces(), &game.sound_loops(), &[])?;
    if let Value::Object(fields) = &mut data {
        let late: Vec<_> = (0..G::PLAYERS).map(|player| server.late_ticks(player)).collect();
        fields.insert("late_ticks".to_string(), json!(late));
    }
    Ok(Envelope::success(format!("{} after {} ticks", status_name(status), server.ticks()), data))
}

/// What joining cost, as it is told at the end.
#[derive(Default)]
struct Seen {
    corrections: u64,
    replayed: usize,
    most_replayed: usize,
    stopped: u64,
    times_away: u64,
    round_trip: Duration,
}

/// Plays an input log as one more player of a game that somebody serves, until one of both ends.
pub(crate) fn join<G: Game>(game: &G, options: &JoinOptions) -> Result<Envelope, Envelope> {
    let (scene, inputs) = (options.scene.clone(), options.inputs.clone());
    let (levels, inputs) = Files { scene, inputs, from: SavedGame::default() }.read(game)?;
    let mut guest = Guest::new(game, levels.levels(), new_key())?;
    let connect = || Line::to(&options.address, options.fingerprint.as_deref());
    let mut line = connect().map_err(|problem| no_network(&problem))?;
    let clock = Clock::start();
    let (mut seen, mut lost_at) = (Seen::default(), None);
    let has_played_all = |guest: &mut Guest<'_, G>| {
        guest.client().is_some_and(|client| client.sure_ticks() >= inputs.ticks)
    };
    while !guest.is_over() && !has_played_all(&mut guest) {
        let now = clock.now();
        while let Some(packet) = line.arrived() {
            // What is not of this game is as good as lost.
            let _ignored = guest.receive(&packet, now).ok();
        }
        if let Some(refusal) = guest.refusal() {
            return Err(Envelope::check_failed(refusal.to_string(), Value::Null).with_next(
                "Both sides need the same program and the same scene, and a free place.",
            ));
        }
        match line.state() {
            State::Open => lost_at = None,
            State::Coming => {}
            State::Broken(problem) => {
                let since = *lost_at.get_or_insert(now);
                if guest.client().is_none() || now.saturating_sub(since) > PATIENCE {
                    return Err(no_network(&problem));
                }
                thread::sleep(IDLE_TURN);
                line = connect().map_err(|problem| no_network(&problem))?;
                guest.reconnected();
                seen.times_away = seen.times_away.saturating_add(1);
            }
        }
        if let Some(client) = guest.client() {
            let settled = client.settle()?;
            seen.corrections = seen.corrections.saturating_add((settled.replayed > 0).into());
            seen.replayed = seen.replayed.saturating_add(settled.replayed);
            seen.most_replayed = seen.most_replayed.max(settled.replayed);
            let mut has_played = client.next_at().is_none();
            while client.next_at().is_some_and(|due| due <= now) {
                has_played = true;
                if !client.play(&inputs.of_player(options.player, client.ticks())) {
                    seen.stopped = seen.stopped.saturating_add(1);
                    break;
                }
            }
            if !has_played {
                thread::sleep(TURN);
                continue;
            }
        }
        if let Some(packet) = guest.packet(now) {
            line.send(&packet);
        }
        seen.round_trip = line.round_trip().unwrap_or(seen.round_trip);
        thread::sleep(TURN);
    }
    // So that the server knows that it is known. If all are lost it only waits a little longer.
    for _ in 0..3 {
        if let Some(packet) = guest.packet(clock.now()) {
            line.send(&packet);
        }
        thread::sleep(TURN);
    }
    let Some(client) = guest.client() else {
        return Err(Envelope::check_failed("the game never began", Value::Null));
    };
    let data = json!({
        "player": client.player(),
        "ticks": client.sure_ticks(),
        "hash": format!("{:016x}", client.sure().hash()?),
        "corrections": seen.corrections,
        "replayed_ticks": seen.replayed,
        "most_replayed_at_once": seen.most_replayed,
        "stopped_ticks": seen.stopped,
        "times_away": seen.times_away,
        "round_trip_ms": seen.round_trip.as_secs_f64() * 1000.0,
    });
    if let Some(tick) = client.differs_since() {
        let summary = format!("by tick {tick} this was not the game of the server");
        return Err(Envelope::check_failed(summary, data)
            .with_next("Run `verify` with the same files: it finds state kept outside `World`."));
    }
    Ok(Envelope::success(
        format!("Played {} ticks as player {}", client.sure_ticks(), client.player()),
        data,
    ))
}

/// The seeds of the hash maps of Rust come from the randomness of the system, and are different each time.
fn new_key() -> Key {
    let half = || RandomState::new().build_hasher().finish();
    let mut key = Key::default();
    for (byte, random) in
        key.iter_mut().zip(half().to_le_bytes().into_iter().chain(half().to_le_bytes()))
    {
        *byte = random;
    }
    key
}

fn no_network(problem: &Problem) -> Envelope {
    Envelope::tool_missing(
        problem.to_string(),
        "Look whether the server is running, its address and its fingerprint, and whether its UDP port is open.",
    )
}
