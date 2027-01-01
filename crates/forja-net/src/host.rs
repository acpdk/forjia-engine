use std::collections::BTreeMap;
use std::time::Duration;

use forja_core::{Game, HashError, Levels, Simulation, Status};

use crate::greeting::{FORMAT, FromGuest, FromHost, Key, Refusal};
use crate::messages::{read, write};
use crate::{AnyServer, BadPacket};

/// After so long away, the place of a player is for who comes when there is no other.
const LONGEST_AWAY: Duration = Duration::from_secs(30);
/// Who comes and does not say who they are for this long is put out.
const LONGEST_SILENCE_AT_THE_DOOR: Duration = Duration::from_secs(5);

/// A server that gives the places of a game to those who come. `V` is how the connections call each of them.
///
/// The game begins when all the players that it waits for are in.
pub struct Host<'a, G: Game, V> {
    game: &'a G,
    levels: Levels<'a>,
    fingerprint: u64,
    waits_for: usize,
    server: Option<AnyServer<'a, G>>,
    /// Whose each place is, also while they are away.
    places: Vec<Option<Place<V>>>,
    /// The places of those who are connected now.
    visitors: BTreeMap<V, usize>,
    /// Who came and has no place, and when they came.
    strangers: BTreeMap<V, Duration>,
    answers: Vec<(V, FromHost)>,
    is_over: bool,
}

struct Place<V> {
    key: Key,
    /// Nothing while their connection is broken.
    visitor: Option<V>,
    left_at: Duration,
}

impl<'a, G: Game, V: Copy + Ord> Host<'a, G, V> {
    /// Waits for `players`, from 1 to [`Game::PLAYERS`].
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn new(
        game: &'a G,
        levels: impl Into<Levels<'a>>,
        players: usize,
    ) -> Result<Self, HashError> {
        let levels = levels.into();
        Ok(Self {
            game,
            levels,
            fingerprint: Simulation::new(game, levels).world().hash()?,
            waits_for: players.clamp(1, G::PLAYERS),
            server: None,
            places: (0..G::PLAYERS).map(|_| None).collect(),
            visitors: BTreeMap::new(),
            strangers: BTreeMap::new(),
            answers: Vec::new(),
            is_over: false,
        })
    }

    /// The game; nothing until it begins.
    pub fn server(&self) -> Option<&AnyServer<'a, G>> {
        self.server.as_ref()
    }

    /// The numbers of the players who are connected now.
    pub fn present(&self) -> impl Iterator<Item = usize> {
        let places = self.places.iter().enumerate();
        places.filter_map(|(player, place)| place.as_ref()?.visitor.map(|_| player))
    }

    /// Somebody has a connection.
    pub fn came(&mut self, visitor: V, now: Duration) {
        self.strangers.insert(visitor, now);
    }

    /// Their connection broke. A place in a game that began waits for them.
    pub fn went(&mut self, visitor: V, now: Duration) {
        self.strangers.remove(&visitor);
        self.answers.retain(|(to, _)| *to != visitor);
        let Some(player) = self.visitors.remove(&visitor) else { return };
        if let Some(place) = self.places.get_mut(player) {
            match (&self.server, place) {
                (Some(_), Some(place)) => (place.visitor, place.left_at) = (None, now),
                (_, place) => *place = None,
            }
        }
    }

    /// Those who never said who they are, whose connection should be closed.
    pub fn overstayed(&self, now: Duration) -> impl Iterator<Item = V> {
        let strangers = self.strangers.iter();
        strangers
            .filter(move |(_, came)| now.saturating_sub(**came) > LONGEST_SILENCE_AT_THE_DOOR)
            .map(|(visitor, _)| *visitor)
    }

    /// Takes a packet of `visitor`. The game begins here, when the last player that it waits for comes in.
    ///
    /// # Errors
    /// When nobody who plays this game sends it. It then changes nothing.
    pub fn receive(&mut self, visitor: V, packet: &[u8], now: Duration) -> Result<(), BadPacket> {
        match read(packet)? {
            FromGuest::Game(packet) => {
                let player = self.player_of(visitor).ok_or(BadPacket)?;
                self.server.as_mut().ok_or(BadPacket)?.receive(player, &packet, now)
            }
            FromGuest::Got(got) => {
                let player = self.player_of(visitor).ok_or(BadPacket)?;
                let Some(AnyServer::Whole(server)) = &mut self.server else {
                    return Err(BadPacket);
                };
                server.note_got(player, got);
                Ok(())
            }
            FromGuest::Hello { format, game, key } => {
                let answer = match self.place_for(visitor, (format, game, key), now) {
                    Ok(player) => {
                        let copies = match &self.server {
                            Some(AnyServer::Whole(server)) => server.copies_for(player.into()),
                            _ => false,
                        };
                        FromHost::Welcome { player, copies }
                    }
                    Err(refusal) => FromHost::No(refusal),
                };
                // They ask again until they hear it, and one answer for each packet that leaves is enough.
                self.answers.retain(|(to, _)| *to != visitor);
                self.answers.push((visitor, answer));
                Ok(())
            }
        }
    }

    fn player_of(&self, visitor: V) -> Option<usize> {
        self.visitors.get(&visitor).copied()
    }

    fn place_for(
        &mut self,
        visitor: V,
        (format, game, key): (u16, u64, Key),
        now: Duration,
    ) -> Result<u16, Refusal> {
        if format != FORMAT {
            return Err(Refusal::AnotherEngine);
        }
        if game != self.fingerprint {
            return Err(Refusal::AnotherGame);
        }
        let number = |player: usize| u16::try_from(player).map_err(|_| Refusal::Full);
        if let Some(player) = self.player_of(visitor) {
            return number(player);
        }
        let had = |place: &Option<Place<V>>| place.as_ref().is_some_and(|place| place.key == key);
        let before = self.places.iter().position(had);
        let free = || self.places.iter().position(Option::is_none);
        let player = before.or_else(free).or_else(|| self.longest_away(now));
        let player = player.ok_or(Refusal::Full)?;
        let goes_on = |server: &&mut AnyServer<'_, G>| before.is_some() && server.remembers(player);
        if let Some(server) = self.server.as_mut().filter(|server| !goes_on(server)) {
            if self.is_over {
                return Err(Refusal::TooLate);
            }
            server.enter(player, now);
        }
        if let Some(place) = self.places.get_mut(player) {
            // Another connection of the same player may not be known to be broken yet.
            if let Some(old) = place.as_ref().and_then(|place| place.visitor) {
                self.visitors.remove(&old);
            }
            *place = Some(Place { key, visitor: Some(visitor), left_at: now });
        }
        self.visitors.insert(visitor, player);
        self.strangers.remove(&visitor);
        if self.server.is_none() && self.present().count() >= self.waits_for {
            let mut server = AnyServer::new(self.game, self.levels, now);
            self.present().for_each(|player| server.join(player, now));
            self.server = Some(server);
        }
        number(player)
    }

    /// The place of who has been away for the longest time, if it is too long.
    fn longest_away(&self, now: Duration) -> Option<usize> {
        let places = self.places.iter().enumerate();
        let away = places.filter_map(|(player, place)| {
            let place = place.as_ref().filter(|place| place.visitor.is_none())?;
            Some((place.left_at, player))
        });
        let (left_at, player) = away.min()?;
        (now.saturating_sub(left_at) > LONGEST_AWAY).then_some(player)
    }

    /// When the next tick is due; nothing before the game begins nor after its end.
    pub fn next_at(&self) -> Option<Duration> {
        self.server.as_ref().filter(|_| !self.is_over).map(AnyServer::next_at)
    }

    /// Plays the tick that is due. The game is over when the rules say so.
    ///
    /// # Errors
    /// When the game's own state cannot be serialized.
    pub fn play(&mut self, now: Duration) -> Result<(), HashError> {
        if let Some(server) = self.server.as_mut().filter(|_| !self.is_over) {
            server.play(now)?;
            self.is_over = server.game().status() != Status::Playing;
        }
        Ok(())
    }

    /// Ends the game after the ticks that it has.
    pub fn end(&mut self) {
        self.is_over = true;
    }

    /// Whether no more ticks will be played.
    pub fn is_over(&self) -> bool {
        self.is_over
    }

    /// Whether the game is over and everybody who is connected knows how it ended.
    pub fn everybody_knows(&self) -> bool {
        let knows = |server: &AnyServer<'_, G>| self.present().all(|player| server.has_all(player));
        self.is_over && self.server.as_ref().is_none_or(knows)
    }

    /// What to send now and to whom: once after each tick, and a few times each second when none is due.
    pub fn packets(&mut self, now: Duration) -> Vec<(V, Vec<u8>)> {
        let mut packets: Vec<_> =
            self.answers.drain(..).map(|(to, answer)| (to, write(&answer))).collect();
        let Some(server) = &mut self.server else { return packets };
        let server = match server {
            AnyServer::Whole(server) => server,
            AnyServer::Apart(server) => {
                let over = self.is_over.then(|| write(&FromHost::Over { ticks: server.ticks() }));
                for (player, told) in server.packets(now) {
                    let place = self.places.get(player).and_then(Option::as_ref);
                    let Some(visitor) = place.and_then(|place| place.visitor) else { continue };
                    let told = told.into_iter().map(|packet| write(&FromHost::Game(packet)));
                    packets.extend(told.chain(over.clone()).map(|packet| (visitor, packet)));
                }
                return packets;
            }
        };
        for (player, place) in self.places.iter().enumerate() {
            let Some(visitor) = place.as_ref().and_then(|place| place.visitor) else { continue };
            match server.parts_for(player, now) {
                Some(Ok(parts)) if !self.is_over => {
                    let parts = parts.into_iter().map(|part| write(&FromHost::Part(part)));
                    packets.extend(parts.map(|part| (visitor, part)));
                    continue;
                }
                Some(_) => {
                    packets.push((visitor, write(&FromHost::No(Refusal::TooLate))));
                    continue;
                }
                None => {}
            }
            match server.packet_for(player) {
                Some(packet) => packets.push((visitor, write(&FromHost::Game(packet)))),
                None => packets.push((visitor, write(&FromHost::No(Refusal::TooLate)))),
            }
            if self.is_over {
                packets.push((visitor, write(&FromHost::Over { ticks: server.ticks() })));
            }
        }
        packets
    }
}
