use std::time::Duration;

use forja_core::{Game, HashError, Levels, Simulation};

use crate::copy::Receiving;
use crate::greeting::{FORMAT, FromGuest, FromHost, Key, Refusal};
use crate::messages::{read, write};
use crate::{AnyClient, BadPacket, Client};

/// How often a guest asks for a place until it hears an answer.
const BETWEEN_HELLOS: Duration = Duration::from_millis(100);
/// How often it says what it has of a copy.
const BETWEEN_ANSWERS: Duration = Duration::from_millis(20);

/// Who asks a [`Host`](crate::Host) for a place in its game, and then plays there.
///
/// The same one goes on over another connection when the first breaks: call [`Guest::reconnected`].
pub struct Guest<'a, G: Game> {
    game: &'a G,
    levels: Levels<'a>,
    hello: Vec<u8>,
    said_hello: Option<Duration>,
    is_in: bool,
    client: Option<AnyClient<'a, G>>,
    /// The place and the game that is arriving for it, when it had begun.
    entry: Option<(usize, Receiving)>,
    answered: Option<Duration>,
    refusal: Option<Refusal>,
    ends_at: Option<u64>,
}

impl<'a, G: Game> Guest<'a, G> {
    /// `key` must be random: who knows it can take this place.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn new(game: &'a G, levels: impl Into<Levels<'a>>, key: Key) -> Result<Self, HashError> {
        let levels = levels.into();
        let fingerprint = Simulation::new(game, levels).world().hash()?;
        let hello = write(&FromGuest::Hello { format: FORMAT, game: fingerprint, key });
        Ok(Self {
            game,
            levels,
            hello,
            said_hello: None,
            is_in: false,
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

    /// There is a new connection, so the place has to be asked for again.
    pub fn reconnected(&mut self) {
        (self.is_in, self.said_hello, self.entry) = (false, None, None);
    }

    /// Takes a packet of the host.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(&mut self, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        match read(packet)? {
            FromHost::Welcome { player, copies } => {
                let player = usize::from(player);
                if player >= G::PLAYERS {
                    return Err(BadPacket);
                }
                if copies && !self.is_in {
                    self.entry = Some((player, Receiving::default()));
                } else if !copies {
                    self.client
                        .get_or_insert_with(|| AnyClient::new(self.game, self.levels, player));
                }
                self.is_in = true;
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
            FromHost::Game(packet) => {
                self.client.as_mut().ok_or(BadPacket)?.receive(&packet, now)?;
            }
            FromHost::Over { ticks } => self.ends_at = Some(ticks),
        }
        Ok(())
    }

    /// What to send now, if anything: once after each tick, and often before the first.
    pub fn packet(&mut self, now: Duration) -> Option<Vec<u8>> {
        if !self.is_in {
            let is_soon = |said: Duration| now.saturating_sub(said) < BETWEEN_HELLOS;
            if self.said_hello.is_some_and(is_soon) {
                return None;
            }
            self.said_hello = Some(now);
            return Some(self.hello.clone());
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
        Some(write(&FromGuest::Game(client.packet())))
    }
}
