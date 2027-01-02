//! What the servers that share a world say to each other besides the game.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::greeting::{FORMAT, Key};
use crate::micros;
use crate::{LONGEST_SILENCE, begins_at};

/// How often each server says how it is to the others.
const BETWEEN_WORDS: Duration = Duration::from_millis(50);
/// Keys that go in one packet.
const KEYS: usize = 20;
/// How long before the first tick all are told when it is, so that it is known in time if some packets are lost.
const WARNING: Duration = Duration::from_millis(500);
/// A server that hears of the first tick later than this does not begin: the world goes on without it.
const TOO_LATE: i64 = 5_000_000;
/// The most that a clock is moved each time, in microseconds: nobody notices so little.
const NUDGE: i64 = 200;

/// Where one of the servers of a world is, and the place that its zone is around.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServerCard {
    /// Its address and port.
    pub address: String,
    /// What tells it from any other, when the system does not trust it already.
    pub fingerprint: Option<String>,
    /// Each place of the world belongs to the server whose site is the nearest, until one has more players than the
    /// others: then it gives some of its zone to them.
    pub site: [f32; 3],
}

/// What each server of a world knows about all of them.
#[derive(Clone, Debug)]
pub struct Shared {
    /// All of them, in the same order everywhere.
    pub servers: Vec<ServerCard>,
    /// Which one this is.
    pub own: usize,
    /// Who knows it is a server of this world.
    pub secret: Key,
}

/// What a server says to another, always over the line that it opened to it.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum Between {
    Hello { format: u16, game: u64, secret: Key, from: u16 },
    Word(Word),
    Game(Vec<u8>),
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct Word {
    /// Whether this server knows who the other is.
    hears: bool,
    /// When it is said, in the clock of who says it, in microseconds.
    at: i64,
    /// The last word of the other, and for how long it has been here.
    heard: Option<(i64, i64)>,
    /// The next tick, and in how long it is due.
    next: Option<(u64, i64)>,
    /// The players who came through this server, and their keys.
    keys: Vec<(u16, Key)>,
    /// Those that arrived.
    got: Vec<(u16, Key)>,
}

/// The other servers, as this one knows them.
pub(crate) struct Peers<V> {
    pub(crate) shared: Shared,
    game: u64,
    ticks_per_second: u32,
    peers: Vec<Peer<V>>,
    said_at: Option<Duration>,
    /// When the first tick begins.
    begins: Option<Duration>,
}

struct Peer<V> {
    /// How the connections call the line that it opened.
    visitor: Option<V>,
    /// Whether it knows who this server is.
    hears: bool,
    heard: Option<(i64, Duration)>,
    round_trip: Option<i64>,
    /// The keys that it has.
    has: BTreeMap<u16, Key>,
    got: Vec<(u16, Key)>,
}

impl<V: Copy + PartialEq> Peers<V> {
    pub(crate) fn new(shared: Shared, game: u64, ticks_per_second: u32) -> Self {
        let peer = || Peer {
            visitor: None,
            hears: false,
            heard: None,
            round_trip: None,
            has: BTreeMap::new(),
            got: Vec::new(),
        };
        let peers = shared.servers.iter().map(|_| peer()).collect();
        Self { shared, game, ticks_per_second, peers, said_at: None, begins: None }
    }

    /// Whether `player` gets their place from this server.
    pub(crate) fn places(&self, player: usize) -> bool {
        player.checked_rem(self.peers.len()) == Some(self.shared.own)
    }

    /// Which server has this line.
    pub(crate) fn who(&self, visitor: V) -> Option<usize> {
        self.peers.iter().position(|peer| peer.visitor == Some(visitor))
    }

    /// Notes that `visitor` is the server `from`, if it proves it.
    pub(crate) fn meet(
        &mut self,
        visitor: V,
        (format, game, secret): (u16, u64, Key),
        from: u16,
    ) -> bool {
        let is_one = (format, game, secret) == (FORMAT, self.game, self.shared.secret);
        let from = usize::from(from);
        let peer = self.peers.get_mut(from).filter(|_| is_one && from != self.shared.own);
        let Some(peer) = peer else { return false };
        peer.visitor = Some(visitor);
        true
    }

    pub(crate) fn went(&mut self, visitor: V) {
        let gone = self.peers.iter_mut().filter(|peer| peer.visitor == Some(visitor));
        gone.for_each(|peer| peer.visitor = None);
    }

    /// Takes a word of `from`, and gives the keys that it says. The first of those that are there has the clock
    /// for all.
    pub(crate) fn hear(&mut self, from: usize, word: Word, now: Duration) -> Vec<(u16, Key)> {
        let has_the_clock = self.leader(now) == from;
        let Some(peer) = self.peers.get_mut(from) else { return Vec::new() };
        peer.hears = word.hears;
        peer.heard = Some((word.at, now));
        if let Some((said, held)) = word.heard {
            let trip = micros(now).saturating_sub(said).saturating_sub(held).max(0);
            // The shortest says the most: the others waited somewhere.
            let longer = |known: i64| trip.min(known.saturating_add(known / 64).saturating_add(1));
            peer.round_trip = Some(peer.round_trip.map_or(trip, longer));
        }
        peer.got.extend(&word.keys);
        peer.has.extend(word.got);
        if has_the_clock && let (Some((tick, left)), Some(trip)) = (word.next, peer.round_trip) {
            let begins = micros(now)
                .saturating_add(left)
                .saturating_sub(trip / 2)
                .saturating_sub(begins_at(tick, self.ticks_per_second));
            let is_late = micros(now).saturating_sub(begins) > TOO_LATE;
            if self.begins.is_some() || !is_late {
                self.begins = Some(Duration::from_micros(u64::try_from(begins).unwrap_or(0)));
            }
        }
        word.keys
    }

    /// Who has the clock: the first that says something.
    fn leader(&self, now: Duration) -> usize {
        let is_there = |peer: &Peer<V>| {
            peer.heard.is_none_or(|(_, at)| now.saturating_sub(at) < LONGEST_SILENCE)
        };
        let all = self.peers.iter().enumerate();
        let first = all.take(self.shared.own).find(|(_, peer)| is_there(peer));
        first.map_or(self.shared.own, |(it, _)| it)
    }

    /// When the first tick begins, or began; nothing until all the servers know each other.
    pub(crate) fn begins(&mut self, now: Duration) -> Option<Duration> {
        let others = self.peers.iter().enumerate().filter(|(it, _)| *it != self.shared.own);
        let is_ready =
            |peer: &Peer<V>| peer.hears && peer.visitor.is_some() && peer.round_trip.is_some();
        if self.shared.own == 0 && self.begins.is_none() && others.map(|it| it.1).all(is_ready) {
            self.begins = Some(now.saturating_add(WARNING));
        }
        self.begins
    }

    /// How much to move the next tick, now due at `due`, to play it when the server 0 does.
    pub(crate) fn nudge(&self, tick: u64, due: Duration) -> i64 {
        let Some(begins) = self.begins else { return 0 };
        let right = micros(begins).saturating_add(begins_at(tick, self.ticks_per_second));
        right.saturating_sub(micros(due)).clamp(-NUDGE, NUDGE)
    }

    /// What to say now to each of the others. `keys` are those of the players who came through this server.
    pub(crate) fn words(
        &mut self,
        next: Option<(u64, Duration)>,
        keys: &BTreeMap<u16, Key>,
        now: Duration,
    ) -> Vec<(usize, Between)> {
        if self.said_at.is_some_and(|said| now.saturating_sub(said) < BETWEEN_WORDS) {
            return Vec::new();
        }
        self.said_at = Some(now);
        let mut words = Vec::new();
        let own = self.shared.own;
        for (to, peer) in self.peers.iter_mut().enumerate().filter(|(it, _)| *it != own) {
            if !peer.hears {
                let (format, game, secret) = (FORMAT, self.game, self.shared.secret);
                let from = u16::try_from(own).unwrap_or(u16::MAX);
                words.push((to, Between::Hello { format, game, secret, from }));
            }
            let heard = peer.heard.map(|(at, when)| (at, micros(now.saturating_sub(when))));
            let unknown = keys.iter().filter(|(player, key)| peer.has.get(player) != Some(key));
            // Those of the last word are enough: the others are said again.
            let word = Word {
                hears: peer.visitor.is_some(),
                at: micros(now),
                heard,
                next: next.map(|(tick, due)| (tick, micros(due).saturating_sub(micros(now)))),
                keys: unknown.take(KEYS).map(|(player, key)| (*player, *key)).collect(),
                got: peer.got.split_off(peer.got.len().saturating_sub(KEYS)),
            };
            peer.got.clear();
            words.push((to, Between::Word(word)));
        }
        words
    }
}
