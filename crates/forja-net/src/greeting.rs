use crate::copy::{Got, Part};
use crate::several::{Between, ServerCard};
use serde::{Deserialize, Serialize};

/// Changes when the packets do, so that two engines that do not understand each other say so.
pub(crate) const FORMAT: u16 = 6;

/// What tells a player from any other, chosen at random by their computer. Whoever has it takes their place.
pub type Key = [u8; 16];

/// Everything that a guest says to a host.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum FromGuest {
    /// Asks for a place, or for the one that this key had. `game` is the fingerprint of the first tick.
    Hello {
        format: u16,
        game: u64,
        key: Key,
        /// The place that another server of the same world gave.
        player: Option<u16>,
        /// How many of the servers of the world it knows, from the first on.
        knows: u16,
    },
    Game(Vec<u8>),
    /// What arrived of the copy of a game that had begun.
    Got(Got),
    /// It is no guest but another server of the same world.
    Between(Between),
}

/// Everything that a host says to a guest.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum FromHost {
    /// With `copies`, the game comes as it is now, in parts.
    Welcome {
        player: u16,
        copies: bool,
        /// How many servers share the world, and which one this is.
        servers: u16,
        own: u16,
    },
    /// Where one of them is.
    Server(u16, ServerCard),
    Part(Part),
    No(Refusal),
    Game(Vec<u8>),
    /// No tick is played after so many.
    Over {
        ticks: u64,
    },
}

/// Why a host gives no place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum Refusal {
    /// The engines are of versions that do not understand each other.
    AnotherEngine,
    /// The rules or the scene are not the same.
    AnotherGame,
    /// Every place is taken.
    Full,
    /// The game has begun and it cannot be copied, or it is over.
    TooLate,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AnotherEngine => "the server has another version of the engine",
            Self::AnotherGame => "the server has other rules or another scene",
            Self::Full => "every place is taken",
            Self::TooLate => "the game has begun and nobody can enter it now",
        })
    }
}
