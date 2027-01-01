//! Connections between the computers that play one game: encrypted, and without waiting for what is lost.
//!
//! A [`Door`] takes in whoever comes, and a [`Line`] is the way to a door. Both carry packets that may be
//! lost or arrive in another order, which is what the game needs: a packet that is late is worth nothing,
//! and the next one already says the same.
//!
//! They speak WebTransport, which is QUIC as browsers speak it, so one door serves computers, phones and
//! browsers. In a page there is only the `Line`, over the connections of its browser. Everything happens in a
//! thread of their own: no call here waits, but `Door::wait` and [`pause`], which wait as long as they are told.

#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
mod door;
mod fingerprint;
#[cfg(not(target_arch = "wasm32"))]
mod line;
#[cfg(target_arch = "wasm32")]
mod page;
#[cfg(not(target_arch = "wasm32"))]
mod settings;

#[cfg(not(target_arch = "wasm32"))]
pub use door::{Door, Event, Identity, Visitor};
#[cfg(not(target_arch = "wasm32"))]
pub use line::{Line, pause, secret};
#[cfg(target_arch = "wasm32")]
pub use page::{Line, pause, secret};

/// How a [`Line`] is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Nothing is known of the other side yet.
    Coming,
    /// Packets go and come.
    Open,
    /// It will not open again: another line has to be made.
    Broken(Problem),
}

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
