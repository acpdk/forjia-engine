//! The place of a player in a game that somebody serves, with a window or without one. It reads the clock: the
//! network is not a part of the rules.

use std::collections::BTreeMap;
use std::time::Duration;

use clap::Args;
use forja_connect::{Line, Problem, State, pause, secret};
use forja_core::{Game, Simulation, Status};
use forja_net::{AnyClient, Guest};
use forja_schema::InputFrame;
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::levels::LevelFiles;
use crate::save::SavedGame;
use crate::table::{Step, Table};
use crate::times::Clock;

/// Packets are looked at this often. When one arrived is measured with this error.
pub(crate) const TURN: Duration = Duration::from_micros(500);
/// How long somebody who lost the connection tries to come back.
const PATIENCE: Duration = Duration::from_secs(30);
/// How often who lost the connection tries to come back.
pub(crate) const BETWEEN_TRIES: Duration = Duration::from_millis(500);
/// How often a window looks whether the game began.
const BEFORE_THE_START: Duration = Duration::from_millis(8);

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

/// The line to one server, kept while it breaks and comes back.
struct Way {
    line: Line,
    server: ServerPlace,
    lost_at: Option<Duration>,
    tried_at: Duration,
}

impl Way {
    fn to(server: ServerPlace) -> Result<Self, Envelope> {
        Ok(Self { line: server.connect()?, server, lost_at: None, tried_at: Duration::ZERO })
    }
}

/// The place of one player in a game that somebody serves, kept while the connection breaks and comes back.
pub(crate) struct Away<'a, G: Game> {
    guest: Guest<'a, G>,
    /// By the number of the server.
    lines: BTreeMap<usize, Way>,
    /// When to look again whether the game began.
    looks_at: Duration,
    corrections: u64,
    replayed: usize,
    most_replayed: usize,
    stopped: u64,
    times_away: u64,
    /// Whether the first line has the number of its server.
    is_numbered: bool,
    most_lines: usize,
    round_trip: Option<Duration>,
}

impl<'a, G: Game> Away<'a, G> {
    /// Asks for a place, which comes later.
    pub(crate) fn new(
        game: &'a G,
        levels: &'a LevelFiles,
        server: ServerPlace,
    ) -> Result<Self, Envelope> {
        Ok(Self {
            guest: Guest::new(
                game,
                levels.levels(),
                secret().map_err(|problem| no_network(&problem))?,
            )?,
            // The first one is called 0 until it says its number.
            lines: [(0, Way::to(server)?)].into(),
            looks_at: Duration::ZERO,
            corrections: 0,
            replayed: 0,
            most_replayed: 0,
            stopped: 0,
            times_away: 0,
            is_numbered: false,
            most_lines: 0,
            round_trip: None,
        })
    }

    /// Waits until the server gives a place.
    pub(crate) async fn enter(
        game: &'a G,
        levels: &'a LevelFiles,
        server: ServerPlace,
        clock: Clock,
    ) -> Result<Self, Envelope> {
        let mut away = Self::new(game, levels, server)?;
        while away.client().is_none() {
            away.hear(clock.now())?;
            away.play(clock.now(), &InputFrame::default());
            pause(TURN).await;
        }
        Ok(away)
    }

    /// Nothing until the server gives a place.
    pub(crate) fn client(&mut self) -> Option<&mut AnyClient<'a, G>> {
        self.guest.client()
    }

    /// Takes what arrived and puts right what was guessed wrong. Call it often, and just before each tick.
    ///
    /// Fails when there is no place, or no connection for too long.
    pub(crate) fn hear(&mut self, now: Duration) -> Result<(), Envelope> {
        if self.guest.is_over() {
            return Ok(());
        }
        for (server, way) in &mut self.lines {
            while let Some(packet) = way.line.arrived() {
                // What is not of this game is as good as lost.
                let _ignored = self.guest.receive(*server, &packet, now).ok();
            }
        }
        if let Some(refusal) = self.guest.refusal() {
            return Err(Envelope::check_failed(refusal.to_string(), Value::Null).with_next(
                "Both sides need the same program and the same scene, and a free place.",
            ));
        }
        self.choose_lines()?;
        let mut is_cut = true;
        let mut problem = None;
        for (server, way) in &mut self.lines {
            match way.line.state() {
                State::Open => way.lost_at = None,
                State::Coming => {}
                State::Broken(why) => {
                    way.lost_at.get_or_insert(now);
                    problem = Some(why);
                    if self.guest.client().is_some()
                        && now.saturating_sub(way.tried_at) >= BETWEEN_TRIES
                    {
                        way.tried_at = now;
                        way.line = way.server.connect()?;
                        self.guest.reconnected(*server);
                        self.times_away = self.times_away.saturating_add(1);
                    }
                }
            }
            is_cut &= way.lost_at.is_some_and(|since| now.saturating_sub(since) > PATIENCE);
        }
        // While one server is there, the game goes on.
        if let Some(problem) = problem.filter(|_| is_cut || self.guest.client().is_none()) {
            return Err(no_network(&problem));
        }
        if let Some(client) = self.guest.client() {
            let replayed = client.settle()?.replayed;
            self.corrections = self.corrections.saturating_add((replayed > 0).into());
            self.replayed = self.replayed.saturating_add(replayed);
            self.most_replayed = self.most_replayed.max(replayed);
        }
        Ok(())
    }

    /// Has a line to each server that the guest needs, and no other.
    fn choose_lines(&mut self) -> Result<(), Envelope> {
        let Some(first) = self.guest.first() else { return Ok(()) };
        if !self.is_numbered {
            self.is_numbered = true;
            let way = self.lines.remove(&0);
            self.lines.extend(way.map(|way| (first, way)));
        }
        let needed = self.guest.servers();
        self.lines.retain(|server, _| needed.iter().any(|(it, _)| it == server));
        let mut new = Vec::new();
        for (server, card) in needed {
            if let Some(card) = card.filter(|_| !self.lines.contains_key(&server)) {
                let place = ServerPlace::new(card.address.clone(), card.fingerprint.clone());
                self.lines.insert(server, Way::to(place)?);
                new.push(server);
            }
        }
        new.into_iter().for_each(|server| self.guest.reconnected(server));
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
        for (server, packet) in self.guest.packets(now) {
            if let Some(way) = self.lines.get(&server) {
                way.line.send(&packet);
            }
        }
        let round_trip = self.lines.values().filter_map(|way| way.line.round_trip()).max();
        self.round_trip = round_trip.or(self.round_trip);
        self.most_lines = self.most_lines.max(self.lines.len());
    }

    /// Leaves, and tells how it was.
    async fn leave(mut self, now: Duration) -> Result<(String, Value), Envelope> {
        // So that the server knows that the end is known. If all are lost it only waits a little longer.
        for _ in 0..3 {
            self.tell(now);
            pause(TURN).await;
        }
        let Some(client) = self.guest.client() else {
            return Err(Envelope::check_failed("the game never began", Value::Null));
        };
        let data = json!({
            "player": client.player(),
            "ticks": client.sure_ticks(),
            "hash": client.hash()?.map(|hash| format!("{hash:016x}")),
            "things": client.sure().bodies.len(),
            "corrections": self.corrections,
            "replayed_ticks": self.replayed,
            "most_replayed_at_once": self.most_replayed,
            "stopped_ticks": self.stopped,
            "times_away": self.times_away,
            "most_servers_at_once": self.most_lines,
            "round_trip_ms": self.round_trip.map(|it| it.as_secs_f64() * 1000.0),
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
            Status::Won | Status::Lost | Status::Left => Step::Ended,
        }
    }

    fn is_over(&mut self) -> bool {
        // How the game ended is seen for a moment.
        self.guest.is_over() && self.look(Simulation::status) == Status::Playing
    }

    async fn finish(self, now: Duration) -> Result<(Envelope, Value), Envelope> {
        let (summary, data) = self.leave(now).await?;
        Ok((Envelope::success(summary, Value::Null), data))
    }
}

/// Plays an input log as one more player of a game that somebody serves, until one of both ends.
pub(crate) async fn join<G: Game>(game: &G, options: &JoinOptions) -> Result<Envelope, Envelope> {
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
        pause(TURN).await;
    }
    let (summary, data) = away.leave(clock.now()).await?;
    Ok(Envelope::success(summary, data))
}

pub(crate) fn no_network(problem: &Problem) -> Envelope {
    Envelope::tool_missing(
        problem.to_string(),
        "Look whether the server is running, its address and its fingerprint, and whether its UDP port is open.",
    )
}
