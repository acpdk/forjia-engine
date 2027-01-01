use std::collections::BTreeMap;
use std::time::Duration;

use forja_core::{Game, HashError, Levels, Simulation};

use crate::copy::Receiving;
use crate::greeting::{FORMAT, FromGuest, FromHost, Key, Refusal};
use crate::messages::{read, write};
use crate::several::ServerCard;
use crate::{AnyClient, ApartClient, BadPacket, Client};

/// How often a guest asks for a place until it hears an answer.
const BETWEEN_HELLOS: Duration = Duration::from_millis(100);
/// How often it says what it has of a copy.
const BETWEEN_ANSWERS: Duration = Duration::from_millis(20);

/// Who asks a [`Host`](crate::Host) for a place in its game, and then plays there.
///
/// The same one goes on over another connection when the first breaks: call [`Guest::reconnected`]. When several
/// servers share the world, it needs a line to each of [`Guest::servers`], which change while it plays.
pub struct Guest<'a, G: Game> {
    game: &'a G,
    levels: Levels<'a>,
    fingerprint: u64,
    key: Key,
    /// The one through which they came.
    first: usize,
    /// How many servers there are, and where; nothing until the first one answers.
    count: Option<usize>,
    cards: Vec<ServerCard>,
    player: Option<u16>,
    lines: BTreeMap<usize, Greeted>,
    client: Option<AnyClient<'a, G>>,
    /// The place and the game that is arriving for it, when it had begun.
    entry: Option<(usize, Receiving)>,
    answered: Option<Duration>,
    refusal: Option<Refusal>,
    ends_at: Option<u64>,
}

/// How far the greeting with one server is.
#[derive(Default)]
struct Greeted {
    said_hello: Option<Duration>,
    is_in: bool,
}

impl<'a, G: Game> Guest<'a, G> {
    /// `key` must be random: who knows it can take this place.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, key: Key) -> Result<Self, HashError> {
        let levels = levels.into();
        let fingerprint = Simulation::new(game, levels).world().hash()?;
        Ok(Self {
            game,
            levels,
            fingerprint,
            key,
            first: 0,
            count: None,
            cards: Vec::new(),
            player: None,
            lines: BTreeMap::new(),
            client: None,
            entry: None,
            answered: None,
            refusal: None,
            ends_at: None,
        })
    }

    /// The game of this player, since they have a place.
    pub fn client(&mut self) -> Option<&mut AnyClient<'a, G>> {
        self.client.as_mut()
    }

    /// When the next tick is due; nothing before the game begins.
    pub fn next_at(&self) -> Option<Duration> {
        self.client.as_ref()?.next_at()
    }

    /// Why there is no place here for them.
    pub fn refusal(&self) -> Option<Refusal> {
        self.refusal
    }

    /// Whether the server ended the game and all of it was played here.
    pub fn is_over(&self) -> bool {
        self.ends_at.is_some() && self.client.as_ref().map(AnyClient::sure_ticks) >= self.ends_at
    }

    /// The number of the server whose line was the first; nothing until it answers. Until then it is called 0.
    pub fn first(&self) -> Option<usize> {
        self.count.map(|_| self.first)
    }

    /// The servers to which a line is needed now, and where they are when it is not the only one.
    pub fn servers(&self) -> Vec<(usize, Option<&ServerCard>)> {
        let needed = match &self.client {
            Some(AnyClient::Apart(client)) => client.servers().collect(),
            _ => vec![self.first],
        };
        needed.into_iter().map(|server| (server, self.cards.get(server))).collect()
    }

    /// There is a new line to `server`, or there is none, so the place has to be asked for again.
    pub fn reconnected(&mut self, server: usize) {
        self.lines.remove(&server);
        self.entry = None;
    }

    /// Takes a packet of the server `from`.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(&mut self, from: usize, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        match read(packet)? {
            FromHost::Server(number, card) => {
                // They come in order, and some again.
                if usize::from(number) == self.cards.len() && self.client.is_none() {
                    self.cards.push(card);
                }
            }
            FromHost::Welcome { player, copies, servers, own } => {
                if usize::from(player) >= G::PLAYERS || own >= servers {
                    return Err(BadPacket);
                }
                if self.count.is_none() {
                    let greeted = self.lines.remove(&from);
                    self.first = own.into();
                    self.count = Some(servers.into());
                    self.lines.extend(greeted.map(|greeted| (self.first, greeted)));
                }
                self.player = Some(player);
                self.enter(own.into(), player.into(), copies);
            }
            FromHost::Part(part) => {
                // One that was late on its way, when the game is here.
                let Some((player, receiving)) = &mut self.entry else { return Ok(()) };
                if let Some((tick, (last, save))) = receiving.take(part) {
                    let game = Simulation::resume(self.game, self.levels, &save);
                    let game = game.map_err(|_| BadPacket)?;
                    if last.len() != G::PLAYERS {
                        return Err(BadPacket);
                    }
                    let client = Client::from(game, (tick, last), *player);
                    self.client = Some(AnyClient::Whole(Box::new(client)));
                    self.entry = None;
                }
            }
            FromHost::No(refusal) => self.refusal = Some(refusal),
            FromHost::Game(packet) => match self.client.as_mut().ok_or(BadPacket)? {
                AnyClient::Apart(client) => client.receive_from(from, &packet, now)?,
                AnyClient::Whole(client) => client.receive(&packet, now)?,
            },
            FromHost::Over { ticks } => self.ends_at = Some(ticks),
        }
        Ok(())
    }

    /// There is a place, and the game begins here if all that it needs is known.
    fn enter(&mut self, server: usize, player: usize, copies: bool) {
        let count = self.count.unwrap_or(1);
        if count > 1 && self.cards.len() < count {
            return;
        }
        let line = self.lines.entry(server).or_default();
        if copies && !line.is_in {
            self.entry = Some((player, Receiving::default()));
        } else if !copies && self.client.is_none() {
            self.client = Some(if count > 1 {
                let sites = self.cards.iter().map(|card| card.site.into()).collect();
                let client =
                    ApartClient::of_several(self.game, self.levels, player, sites, self.first);
                AnyClient::Apart(Box::new(client))
            } else {
                AnyClient::new(self.game, self.levels, player)
            });
        }
        if count > 1
            && !line.is_in
            && let Some(AnyClient::Apart(client)) = &mut self.client
        {
            client.reconnected(server);
        }
        line.is_in = true;
    }

    /// What to send now and to which server: once after each tick, and often before the first.
    pub fn packets(&mut self, now: Duration) -> Vec<(usize, Vec<u8>)> {
        if let Some(AnyClient::Apart(client)) = &mut self.client {
            client.look_for_server(now);
        }
        let servers: Vec<usize> = self.servers().into_iter().map(|(server, _)| server).collect();
        self.lines.retain(|server, _| servers.contains(server));
        let packets = servers.into_iter().map(|server| Some((server, self.packet(server, now)?)));
        packets.collect::<Vec<_>>().into_iter().flatten().collect()
    }

    fn packet(&mut self, server: usize, now: Duration) -> Option<Vec<u8>> {
        let line = self.lines.entry(server).or_default();
        if !line.is_in {
            let is_soon = |said: Duration| now.saturating_sub(said) < BETWEEN_HELLOS;
            if line.said_hello.is_some_and(is_soon) {
                return None;
            }
            line.said_hello = Some(now);
            return Some(write(&FromGuest::Hello {
                format: FORMAT,
                game: self.fingerprint,
                key: self.key,
                player: self.player,
                knows: u16::try_from(self.cards.len()).unwrap_or(u16::MAX),
            }));
        }
        if let Some((_, receiving)) = &self.entry {
            let is_soon = |said: Duration| now.saturating_sub(said) < BETWEEN_ANSWERS;
            if self.answered.is_some_and(is_soon) {
                return None;
            }
            self.answered = Some(now);
            return Some(write(&FromGuest::Got(receiving.got())));
        }
        // Who has a copy says so before the server tells what came after.
        let has_begun =
            |client: &&AnyClient<'_, G>| client.next_at().is_some() || client.ticks() > 0;
        let client = self.client.as_ref().filter(has_begun)?;
        Some(write(&FromGuest::Game(match client {
            AnyClient::Apart(client) => client.packet_for(server),
            AnyClient::Whole(client) => client.packet(),
        })))
    }
}
