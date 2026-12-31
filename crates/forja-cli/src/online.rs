//! Serves a game to those who play it from other places, and joins one without a window. These commands read the
//! clock: the network is not a part of the rules.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::net::SocketAddr;
use std::thread;
use std::time::Duration;

use clap::Args;
use forja_connect::{Door, Event, Identity, Line, Problem, State};
use forja_core::{Game, Simulation, Status};
use forja_net::{Client, Guest, Host, Key};
use forja_schema::InputFrame;
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::levels::LevelFiles;
use crate::report::{describe, status_name};
use crate::save::SavedGame;
use crate::table::{Step, Table};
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
/// How often who lost the connection tries to come back.
const BETWEEN_TRIES: Duration = Duration::from_millis(500);
/// How often a window looks whether the game began.
const BEFORE_THE_START: Duration = Duration::from_millis(8);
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

#[derive(Args, Clone)]
pub(crate) struct ServerPlace {
    /// Where the server is, such as `203.0.113.7:4433`
    address: String,
    /// The one that `serve` wrote. Without it, this computer has to trust the certificate of the server
    #[arg(long)]
    fingerprint: Option<String>,
}

impl ServerPlace {
    pub(crate) fn new(address: String, fingerprint: Option<String>) -> Self {
        Self { address, fingerprint }
    }

    fn connect(&self) -> Result<Line, Envelope> {
        Line::to(&self.address, self.fingerprint.as_deref()).map_err(|problem| no_network(&problem))
    }
}

#[derive(Args)]
pub(crate) struct JoinOptions {
    #[command(flatten)]
    server: ServerPlace,
    scene: String,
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

/// The place of one player in a game that somebody serves, kept while the connection breaks and comes back.
pub(crate) struct Away<'a, G: Game> {
    guest: Guest<'a, G>,
    line: Line,
    server: ServerPlace,
    lost_at: Option<Duration>,
    /// When to look again whether the game began.
    looks_at: Duration,
    tried_at: Duration,
    corrections: u64,
    replayed: usize,
    most_replayed: usize,
    stopped: u64,
    times_away: u64,
    round_trip: Duration,
}

impl<'a, G: Game> Away<'a, G> {
    /// Asks for a place, which comes later.
    pub(crate) fn new(
        game: &'a G,
        levels: &'a LevelFiles,
        server: ServerPlace,
    ) -> Result<Self, Envelope> {
        Ok(Self {
            guest: Guest::new(game, levels.levels(), new_key())?,
            line: server.connect()?,
            server,
            lost_at: None,
            looks_at: Duration::ZERO,
            tried_at: Duration::ZERO,
            corrections: 0,
            replayed: 0,
            most_replayed: 0,
            stopped: 0,
            times_away: 0,
            round_trip: Duration::ZERO,
        })
    }

    /// Waits until the server gives a place.
    pub(crate) fn enter(
        game: &'a G,
        levels: &'a LevelFiles,
        server: ServerPlace,
        clock: Clock,
    ) -> Result<Self, Envelope> {
        let mut away = Self::new(game, levels, server)?;
        while away.client().is_none() {
            away.hear(clock.now())?;
            away.play(clock.now(), &InputFrame::default());
            thread::sleep(TURN);
        }
        Ok(away)
    }

    /// Nothing until the server gives a place.
    pub(crate) fn client(&mut self) -> Option<&mut Client<'a, G>> {
        self.guest.client()
    }

    /// Takes what arrived and puts right what was guessed wrong. Call it often, and just before each tick.
    ///
    /// Fails when there is no place, or no connection for too long.
    pub(crate) fn hear(&mut self, now: Duration) -> Result<(), Envelope> {
        if self.guest.is_over() {
            return Ok(());
        }
        while let Some(packet) = self.line.arrived() {
            // What is not of this game is as good as lost.
            let _ignored = self.guest.receive(&packet, now).ok();
        }
        if let Some(refusal) = self.guest.refusal() {
            return Err(Envelope::check_failed(refusal.to_string(), Value::Null).with_next(
                "Both sides need the same program and the same scene, and a free place.",
            ));
        }
        match self.line.state() {
            State::Open => self.lost_at = None,
            State::Coming => {}
            State::Broken(problem) => {
                let since = *self.lost_at.get_or_insert(now);
                if self.guest.client().is_none() || now.saturating_sub(since) > PATIENCE {
                    return Err(no_network(&problem));
                }
                if now.saturating_sub(self.tried_at) >= BETWEEN_TRIES {
                    self.tried_at = now;
                    self.line = self.server.connect()?;
                    self.guest.reconnected();
                    self.times_away = self.times_away.saturating_add(1);
                }
            }
        }
        if let Some(client) = self.guest.client() {
            let replayed = client.settle()?.replayed;
            self.corrections = self.corrections.saturating_add((replayed > 0).into());
            self.replayed = self.replayed.saturating_add(replayed);
            self.most_replayed = self.most_replayed.max(replayed);
        }
        Ok(())
    }

    /// Plays the tick that is due, if one is, and tells the server. Returns whether it was played: nothing is
    /// before the game begins, nor when nothing has been heard for too long.
    pub(crate) fn play(&mut self, now: Duration, holds: &InputFrame) -> bool {
        let mut has_played = false;
        if let Some(client) = self.guest.client()
            && let Some(due) = client.next_at()
        {
            if due > now {
                return false;
            }
            has_played = client.play(holds);
            self.stopped = self.stopped.saturating_add((!has_played).into());
        }
        self.tell(now);
        has_played
    }

    fn tell(&mut self, now: Duration) {
        if let Some(packet) = self.guest.packet(now) {
            self.line.send(&packet);
        }
        self.round_trip = self.line.round_trip().unwrap_or(self.round_trip);
    }

    /// Leaves, and tells how it was.
    fn leave(mut self, now: Duration) -> Result<(String, Value), Envelope> {
        // So that the server knows that the end is known. If all are lost it only waits a little longer.
        for _ in 0..3 {
            self.tell(now);
            thread::sleep(TURN);
        }
        let Some(client) = self.guest.client() else {
            return Err(Envelope::check_failed("the game never began", Value::Null));
        };
        let data = json!({
            "player": client.player(),
            "ticks": client.sure_ticks(),
            "hash": format!("{:016x}", client.sure().hash()?),
            "corrections": self.corrections,
            "replayed_ticks": self.replayed,
            "most_replayed_at_once": self.most_replayed,
            "stopped_ticks": self.stopped,
            "times_away": self.times_away,
            "round_trip_ms": self.round_trip.as_secs_f64() * 1000.0,
        });
        if let Some(tick) = client.differs_since() {
            let summary = format!("by tick {tick} this was not the game of the server");
            return Err(Envelope::check_failed(summary, data).with_next(
                "Run `verify` with the same files: it finds state kept outside `World`.",
            ));
        }
        let summary = format!("Played {} ticks as player {}", client.sure_ticks(), client.player());
        Ok((summary, data))
    }
}

impl<'a, G: Game> Table<'a, G> for Away<'a, G> {
    const WAITS_FOR_THE_PLAYER: bool = false;

    fn look<R>(&mut self, show: impl FnOnce(&Simulation<'a, G>) -> R) -> R {
        match self.guest.client() {
            Some(client) => client.as_seen(show),
            None => unreachable!("`enter` waits for it, and it never goes away"),
        }
    }

    fn left(&self, now: Duration) -> Duration {
        self.guest.next_at().unwrap_or(self.looks_at).saturating_sub(now)
    }

    fn prepare(&mut self, now: Duration) -> Result<(), Envelope> {
        self.hear(now)
    }

    fn step(&mut self, holds: &InputFrame, now: Duration) -> Step {
        let has_played = self.play(now, holds);
        self.looks_at = now.saturating_add(BEFORE_THE_START);
        match self.look(Simulation::status) {
            Status::Playing if has_played => Step::Played,
            Status::Playing => Step::Waiting,
            Status::Won | Status::Lost => Step::Ended,
        }
    }

    fn is_over(&mut self) -> bool {
        // How the game ended is seen for a moment.
        self.guest.is_over() && self.look(Simulation::status) == Status::Playing
    }

    fn finish(self, now: Duration) -> Result<(Envelope, Value), Envelope> {
        let (summary, data) = self.leave(now)?;
        Ok((Envelope::success(summary, Value::Null), data))
    }
}

/// Plays an input log as one more player of a game that somebody serves, until one of both ends.
pub(crate) fn join<G: Game>(game: &G, options: &JoinOptions) -> Result<Envelope, Envelope> {
    let (scene, inputs) = (options.scene.clone(), options.inputs.clone());
    let (levels, inputs) = Files { scene, inputs, from: SavedGame::default() }.read(game)?;
    let mut away = Away::new(game, &levels, options.server.clone())?;
    let clock = Clock::start();
    while !away.is_over() {
        let now = clock.now();
        away.hear(now)?;
        if away.client().is_some_and(|client| client.sure_ticks() >= inputs.ticks) {
            break;
        }
        loop {
            let tick = away.client().map_or(0, |client| client.ticks());
            if !away.play(now, &inputs.of_player(options.player, tick)) {
                break;
            }
        }
        thread::sleep(TURN);
    }
    let (summary, data) = away.leave(clock.now())?;
    Ok(Envelope::success(summary, data))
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
