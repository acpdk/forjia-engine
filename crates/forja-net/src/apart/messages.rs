use forja_schema::Controls;
use serde::{Deserialize, Serialize};

use crate::apart::motion::Motion;
use crate::held::Held;

/// Which packets arrived: the last one, and which of the 64 before it, the nearest in the lowest bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
pub(super) struct Got {
    pub(super) last: u32,
    before: u64,
}

impl Got {
    /// Notes that the packet `number` arrived. False when a later one was there: it is as if it were lost.
    pub(super) fn take(&mut self, number: u32) -> bool {
        let Some(later) = number.checked_sub(self.last).and_then(|it| it.checked_sub(1)) else {
            return false;
        };
        let before = self.before.checked_shl(1).unwrap_or_default() | u64::from(self.last > 0);
        *self = Self { last: number, before: before.checked_shl(later).unwrap_or_default() };
        true
    }

    /// Whether the packet `number`, not later than the last, arrived.
    pub(super) fn has(self, number: u32) -> bool {
        match self.last.saturating_sub(number).checked_sub(1) {
            None => true,
            Some(ago) => self.before.checked_shr(ago).unwrap_or_default() & 1 == 1,
        }
    }
}

/// What a client says in each tick.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(super) struct FromClient {
    pub(super) got: Got,
    /// The tick of the first of `holds`.
    pub(super) first: u64,
    /// What the player does, each with for how many ticks.
    pub(super) holds: Vec<(u16, Held)>,
    /// Whether it believes that the player is in the zone of this server. Only that one puts in the game who is
    /// nowhere.
    pub(super) is_home: bool,
}

/// What a server says to another before the same as to a client.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub(super) struct Share {
    /// How much its zone has grown.
    pub(super) grown: f32,
    /// How many players are in it.
    pub(super) players: u16,
    /// The servers of which it hears nothing.
    pub(super) silent: Vec<u16>,
    /// How many times it took the other for gone, and forgot what it had heard of it.
    pub(super) forgot: u32,
}

/// What the server says to each client some times each second.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(super) struct FromServer {
    pub(super) head: Head,
    pub(super) news: Vec<News>,
}

impl FromServer {
    /// Whether the players could do what it says, in a game with these controls.
    pub(super) fn is_possible(&self, players: usize, controls: &Controls) -> bool {
        self.news.iter().all(|news| match news {
            News::Does(player, held) => {
                let held = held.as_ref();
                usize::from(*player) < players && held.is_none_or(|held| held.is_possible(controls))
            }
            News::Lives(player, _) => usize::from(*player) < players,
            News::Grown(_, grown) => !grown.is_nan(),
            _ => true,
        })
    }
}

/// What every packet of the server begins with.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(super) struct Head {
    /// Packets are counted from 1.
    pub(super) number: u32,
    /// Ticks played.
    pub(super) tick: u64,
    /// How long before it was needed a tick of this client arrived, in microseconds.
    pub(super) arrival: Option<(u64, i64)>,
    /// From where the places are told.
    pub(super) origin: [i32; 3],
}

/// By what number something goes in the packets.
pub(super) type Number = u32;

/// Something that the client did not know.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(super) enum News {
    Moves(Number, Motion),
    /// A part of what something is besides how it moves.
    Is {
        number: Number,
        version: u32,
        place: u16,
        of: u16,
        bytes: Vec<u8>,
    },
    /// It is far now, or no more. True when it goes on and another server tells of it.
    Gone(Number, bool),
    /// Only from server to server: from this version on, and from where this says, it is of the one that hears it.
    Yours(Number, u32, Motion),
    /// What a player near this one does since now.
    Does(u16, Option<Held>),
    /// Only from server to server: whether a player is in its zone.
    Lives(u16, bool),
    /// Only to who is not in this zone: the server in whose zone they are.
    At(u16),
    /// Only to the clients: how much the zone of a server has grown, without end downwards when it is gone.
    Grown(u16, f32),
}

/// The number of what is [of no place](forja_core::World::surroundings).
pub(super) const SURROUNDINGS: Number = 0;

/// What an entity is.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(super) struct Told {
    pub(super) id: String,
    /// JSON of what is not as in the scene, or as in an entity without anything.
    /// Nothing when the rules removed it from the scene.
    pub(super) changes: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_known_which_packets_arrived() {
        let mut got = Got::default();
        let arrive = [1, 2, 5, 4, 6, 69];
        assert_eq!(arrive.map(|number| got.take(number)), [true, true, true, false, true, true]);
        assert_eq!([69, 68, 6, 5].map(|number| got.has(number)), [true, false, true, true]);
        assert_eq!([4, 3, 2, 1].map(|number| got.has(number)), [false; 4], "too long ago to know");
        assert!(got.take(1_000) && !got.has(69));
    }
}
