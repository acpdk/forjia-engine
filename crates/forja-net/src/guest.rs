use std::time::Duration;

use forja_core::{Game, HashError, Levels, Simulation};

use crate::greeting::{FORMAT, FromGuest, FromHost, Key, Refusal};
use crate::messages::{read, write};
use crate::{BadPacket, Client};

/// How often a guest asks for a place until it hears an answer.
const BETWEEN_HELLOS: Duration = Duration::from_millis(100);

/// Who asks a [`Host`](crate::Host) for a place in its game, and then plays there.
///
/// The same one goes on over another connection when the first breaks: call [`Guest::reconnected`].
pub struct Guest<'a, G: Game> {
    game: &'a G,
    levels: Levels<'a>,
    hello: Vec<u8>,
    said_hello: Option<Duration>,
    is_in: bool,
    client: Option<Client<'a, G>>,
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
            refusal: None,
            ends_at: None,
        })
    }

    /// The game of this player, since they have a place.
    pub fn client(&mut self) -> Option<&mut Client<'a, G>> {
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
        self.ends_at.is_some() && self.client.as_ref().map(Client::sure_ticks) >= self.ends_at
    }

    /// There is a new connection, so the place has to be asked for again.
    pub fn reconnected(&mut self) {
        (self.is_in, self.said_hello) = (false, None);
    }

    /// Takes a packet of the host.
    ///
    /// # Errors
    /// When it is not a packet of this game. It then changes nothing.
    pub fn receive(&mut self, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        match read(packet)? {
            FromHost::Welcome { player } => {
                let player = usize::from(player);
                if player >= G::PLAYERS {
                    return Err(BadPacket);
                }
                self.is_in = true;
                self.client.get_or_insert_with(|| Client::new(self.game, self.levels, player));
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
        let client = self.client.as_ref().filter(|client| client.next_at().is_some())?;
        Some(write(&FromGuest::Game(client.packet())))
    }
}
