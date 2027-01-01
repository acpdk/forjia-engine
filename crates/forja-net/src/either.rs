//! The two ways to play a game over a network: everybody has the whole of it, or each player what is near.

use std::time::Duration;

use forja_core::{Game, HashError, Levels, Simulation, World};
use forja_schema::InputFrame;

use crate::{ApartClient, ApartServer, BadPacket, Client, Server, Settled};

/// The server of a game, of the kind that [`Game::SIGHT`] says.
pub enum AnyServer<'a, G: Game> {
    /// Everybody has the whole game.
    Whole(Box<Server<'a, G>>),
    /// Each player has what is near them.
    Apart(Box<ApartServer<'a, G>>),
}

impl<'a, G: Game> AnyServer<'a, G> {
    pub(crate) fn new(game: &'a G, levels: Levels<'a>, now: Duration) -> Self {
        if G::SIGHT.is_some() {
            Self::Apart(Box::new(ApartServer::new(game, levels, now)))
        } else {
            Self::Whole(Box::new(Server::new(game, levels, now)))
        }
    }

    /// The game as it is now.
    pub fn game(&self) -> &Simulation<'a, G> {
        match self {
            Self::Whole(server) => server.game(),
            Self::Apart(server) => server.game(),
        }
    }

    /// Ticks played.
    pub fn ticks(&self) -> u64 {
        match self {
            Self::Whole(server) => server.ticks(),
            Self::Apart(server) => server.ticks(),
        }
    }

    /// When the next tick is due.
    pub fn next_at(&self) -> Duration {
        match self {
            Self::Whole(server) => server.next_at(),
            Self::Apart(server) => server.next_at(),
        }
    }

    /// Ticks in which nothing had arrived yet of what `player` did, since the first that arrived.
    pub fn late_ticks(&self, player: usize) -> u64 {
        match self {
            Self::Whole(server) => server.late_ticks(player),
            Self::Apart(server) => server.late_ticks(player),
        }
    }

    /// `player` is in from the start.
    pub(crate) fn join(&mut self, player: usize, now: Duration) {
        match self {
            Self::Whole(server) => server.join(player, now),
            Self::Apart(server) => server.join(player, now),
        }
    }

    /// `player` comes when the game has begun.
    pub(crate) fn enter(&mut self, player: usize, now: Duration) {
        match self {
            Self::Whole(server) => server.enter(player),
            Self::Apart(server) => server.join(player, now),
        }
    }

    pub(crate) fn remembers(&self, player: usize) -> bool {
        match self {
            Self::Whole(server) => server.remembers(player),
            Self::Apart(server) => server.remembers(player),
        }
    }

    pub(crate) fn has_all(&self, player: usize) -> bool {
        match self {
            Self::Whole(server) => server.has_all(player),
            Self::Apart(server) => server.has_all(player),
        }
    }

    pub(crate) fn receive(
        &mut self,
        player: usize,
        packet: &[u8],
        now: Duration,
    ) -> Result<(), BadPacket> {
        match self {
            Self::Whole(server) => server.receive(player, packet, now),
            Self::Apart(server) => server.receive(player, packet, now),
        }
    }

    pub(crate) fn play(&mut self, now: Duration) -> Result<(), HashError> {
        match self {
            Self::Whole(server) => server.play(now),
            Self::Apart(server) => {
                server.play(now);
                Ok(())
            }
        }
    }
}

/// The game of one player, of the kind that [`Game::SIGHT`] says.
pub enum AnyClient<'a, G: Game> {
    /// With the whole game.
    Whole(Box<Client<'a, G>>),
    /// With what is near.
    Apart(Box<ApartClient<'a, G>>),
}

impl<'a, G: Game> AnyClient<'a, G> {
    pub(crate) fn new(game: &'a G, levels: Levels<'a>, player: usize) -> Self {
        if G::SIGHT.is_some() {
            Self::Apart(Box::new(ApartClient::new(game, levels, player)))
        } else {
            Self::Whole(Box::new(Client::new(game, levels, player)))
        }
    }

    /// The number of the player.
    pub fn player(&self) -> usize {
        match self {
            Self::Whole(client) => client.player(),
            Self::Apart(client) => client.player(),
        }
    }

    /// Shows the game to `show` as this player sees it. What was guessed wrong goes to its place little by little.
    pub fn as_seen<R>(&mut self, show: impl FnOnce(&Simulation<'a, G>) -> R) -> R {
        match self {
            Self::Whole(client) => client.as_seen(show),
            Self::Apart(client) => client.as_seen(show),
        }
    }

    /// The last that the server said.
    pub fn sure(&self) -> &World<G::State> {
        match self {
            Self::Whole(client) => client.sure(),
            Self::Apart(client) => client.sure().world(),
        }
    }

    /// The fingerprint of [`AnyClient::sure`]; nothing for who does not have the whole game.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn hash(&self) -> Result<Option<u64>, HashError> {
        match self {
            Self::Whole(client) => client.sure().hash().map(Some),
            Self::Apart(_) => Ok(None),
        }
    }

    /// Ticks played, those that are guessed included.
    pub fn ticks(&self) -> u64 {
        match self {
            Self::Whole(client) => client.ticks(),
            Self::Apart(client) => client.ticks(),
        }
    }

    /// Ticks played of which the server said something.
    pub fn sure_ticks(&self) -> u64 {
        match self {
            Self::Whole(client) => client.sure_ticks(),
            Self::Apart(client) => client.sure_ticks(),
        }
    }

    /// When the next tick is due; nothing until the server says something.
    pub fn next_at(&self) -> Option<Duration> {
        match self {
            Self::Whole(client) => client.next_at(),
            Self::Apart(client) => client.next_at(),
        }
    }

    /// The tick by which this was not the game of the server, which only who has the whole game finds out.
    pub fn differs_since(&self) -> Option<u64> {
        match self {
            Self::Whole(client) => client.differs_since(),
            Self::Apart(_) => None,
        }
    }

    pub(crate) fn receive(&mut self, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        match self {
            Self::Whole(client) => client.receive(packet, now),
            Self::Apart(client) => client.receive(packet, now),
        }
    }

    /// Plays the tick that is due with what the player holds, after [`AnyClient::settle`]. Returns false, and
    /// plays nothing, while nothing is heard of the server.
    pub fn play(&mut self, frame: &InputFrame) -> bool {
        match self {
            Self::Whole(client) => client.play(frame),
            Self::Apart(client) => client.play(frame),
        }
    }

    pub(crate) fn packet(&self) -> Vec<u8> {
        match self {
            Self::Whole(client) => client.packet(),
            Self::Apart(client) => client.packet(),
        }
    }

    /// Takes what the server said, and plays again what was not as guessed.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn settle(&mut self) -> Result<Settled, HashError> {
        match self {
            Self::Whole(client) => client.settle(),
            Self::Apart(client) => Ok(Settled { replayed: client.settle(), ..Settled::default() }),
        }
    }
}
