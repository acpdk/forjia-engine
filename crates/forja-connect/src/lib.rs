//! Connections between the computers that play one game: encrypted, and without waiting for what is lost.
//!
//! A [`Door`] takes in whoever comes, and a [`Line`] is the way to a door. Both carry packets that may be
//! lost or arrive in another order, which is what the game needs: a packet that is late is worth nothing,
//! and the next one already says the same.
//!
//! They speak WebTransport, which is QUIC as browsers speak it, so one door serves computers, phones and
//! browsers. Everything happens in a thread of their own: no call here waits, but [`Door::wait`], which
//! waits as long as it is told.

#![cfg(not(target_arch = "wasm32"))]
#![forbid(unsafe_code)]

mod door;
mod line;
mod settings;

pub use door::{Door, Event, Identity, Visitor};
pub use line::{Line, State};

/// The largest packet that arrives over any network. A larger one is not sent.
pub const MAX_PACKET_BYTES: usize = 1_100;

/// Why a connection could not be opened, in words for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem(String);

impl Problem {
    fn new(what: &str, why: impl std::fmt::Display) -> Self {
        Self(format!("{what}: {why}"))
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Problem {}
