use serde::{Deserialize, Serialize};

/// Changes when the packets do, so that two engines that do not understand each other say so.
pub(crate) const FORMAT: u16 = 1;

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
    },
    Game(Vec<u8>),
}

/// Everything that a host says to a guest.
#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub(crate) enum FromHost {
    Welcome {
        player: u8,
    },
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
    /// The game began so long ago that the server no longer remembers how.
    TooLate,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::AnotherEngine => "the server has another version of the engine",
            Self::AnotherGame => "the server has other rules or another scene",
            Self::Full => "every place is taken",
            Self::TooLate => "the game began too long ago to enter",
        })
    }
}
