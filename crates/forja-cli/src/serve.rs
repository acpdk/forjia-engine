//! Serves a game to those who play it from other places. It reads the clock: the network is not a part of the
//! rules.

use std::net::{Ipv4Addr, SocketAddr};
use std::thread;
use std::time::Duration;

use clap::Args;
use forja_connect::{Door, Event, Identity, Line, State};
use forja_core::Game;
use forja_net::{Host, ServerCard, Shared};
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::levels::LevelFiles;
use crate::online::{BETWEEN_TRIES, TURN, no_network};
use crate::report::{describe, status_name};
use crate::times::Clock;
use crate::world_file::read_world;

/// Where a server listens, unless said otherwise.
const PORT: u16 = 4433;
/// How often something is sent while no tick is due.
const IDLE_TURN: Duration = Duration::from_millis(50);
/// How long the server waits at the end for everybody to know it.
const FAREWELL: Duration = Duration::from_secs(2);
/// A game that nobody plays goes on for this long, as anybody may still come back.
const ALONE: Duration = Duration::from_secs(30);
/// Connections besides those of the players, for who is told that there is no place.
const SPARE_CONNECTIONS: usize = 8;

#[derive(Args)]
pub(crate) struct ServeOptions {
    scene: String,
    /// Address and UDP port of this computer to listen at. With port 0, the system chooses one. It is 0.0.0.0:4433
    /// unless said otherwise and, with `--world`, the port that its file says
    #[arg(long)]
    address: Option<SocketAddr>,
    /// The game begins when so many are in; all that the game can have unless said otherwise
    #[arg(long)]
    players: Option<usize>,
    /// End after this many ticks, if the rules did not end the game before
    #[arg(long)]
    ticks: Option<u64>,
    /// Be one of the servers that share a world: the file that the command `world` wrote, the same for all. The game
    /// begins when all of them are there, and goes on until it is stopped
    #[arg(long, requires = "server", conflicts_with = "players")]
    world: Option<String>,
    /// Which of the servers of `--world` this is, from 0 on
    #[arg(long, requires = "world")]
    server: Option<usize>,
}

/// The way to another server of the same world.
struct Peer {
    number: usize,
    card: ServerCard,
    line: Line,
    tried_at: Duration,
}

impl Peer {
    fn all(shared: &Shared) -> Result<Vec<Self>, Envelope> {
        let others = shared.servers.iter().enumerate().filter(|(it, _)| *it != shared.own);
        let peer = |(number, card): (usize, &ServerCard)| {
            let (line, card) = (Self::line(card)?, card.clone());
            Ok(Self { number, card, line, tried_at: Duration::ZERO })
        };
        others.map(peer).collect()
    }

    fn line(card: &ServerCard) -> Result<Line, Envelope> {
        let line = Line::between_servers(&card.address, card.fingerprint.as_deref());
        line.map_err(|problem| no_network(&problem))
    }

    /// Opens the line again when it breaks. What the other says comes over the one that it opened.
    fn keep(&mut self, now: Duration) -> Result<(), Envelope> {
        while self.line.arrived().is_some() {}
        if matches!(self.line.state(), State::Broken(_))
            && now.saturating_sub(self.tried_at) >= BETWEEN_TRIES
        {
            self.tried_at = now;
            self.line = Self::line(&self.card)?;
        }
        Ok(())
    }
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
    let mut others = Vec::new();
    let mut address = options.address;
    let (mut host, identity) = match options.world.as_deref().zip(options.server) {
        Some((world, own)) => {
            let (shared, identity) = read_world::<G>(world, own)?;
            others = Peer::all(&shared)?;
            let port = shared.servers.get(own).and_then(|it| it.address.rsplit_once(':'));
            let port = port.and_then(|(_, port)| port.parse().ok());
            address = address.or(port.map(|port| (Ipv4Addr::UNSPECIFIED, port).into()));
            (Host::of_several(game, levels.levels(), shared)?, identity)
        }
        None => {
            let identity = Identity::new(&["localhost"]).map_err(|problem| no_network(&problem))?;
            (Host::new(game, levels.levels(), players)?, identity)
        }
    };
    let places = G::PLAYERS.saturating_add(SPARE_CONNECTIONS).saturating_add(others.len());
    let address = address.unwrap_or_else(|| (Ipv4Addr::UNSPECIFIED, PORT).into());
    let mut door =
        Door::open(address, &identity, places).map_err(|problem| no_network(&problem))?;
    let mut open =
        json!({"address": door.address(), "fingerprint": door.fingerprint(), "players": players});
    if let (Value::Object(open), Some(own)) = (&mut open, options.server) {
        open.insert("server".to_string(), json!(own));
    }
    crate::print(&open.to_string(), 0);

    let clock = Clock::start();
    let (mut sent_at, mut seen_at, mut ended_at) = (Duration::ZERO, Duration::ZERO, None);
    loop {
        let now = clock.now();
        while let Some(event) = door.news() {
            match event {
                Event::Came(visitor) => host.came(visitor, now),
                Event::Went(visitor) => host.went(visitor, now),
                // Who sends what is not of this game only wastes their own time.
                Event::Said(visitor, packet) => {
                    let _ignored = host.receive(visitor, &packet, now).ok();
                }
            }
        }
        host.keep_pace(now);
        host.overstayed(now).for_each(|visitor| door.put_out(visitor));
        let is_of_several = options.world.is_some();
        if is_of_several || host.server().is_none() || host.present().next().is_some() {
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
        for (to, packet) in host.packets_for_servers(now) {
            if let Some(other) = others.iter().find(|other| other.number == to) {
                other.line.send(&packet);
            }
        }
        for other in &mut others {
            other.keep(now)?;
        }
        if is_time {
            sent_at = now;
            host.packets(now).into_iter().for_each(|(to, packet)| door.send(to, &packet));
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
