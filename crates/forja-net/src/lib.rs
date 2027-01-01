//! One game played from several places at once.
//!
//! Only what the players do is sent. Every computer plays the same rules, which give the same bits
//! everywhere, so the rules know nothing of the network and nothing has to be marked to be sent.
//!
//! - The [`Server`] decides: what each player did in each tick, and when each tick is played. It never
//!   waits for anybody.
//! - A [`Client`] shows what its own player does at once. It guesses that the others go on as they were,
//!   and when the server says otherwise it plays the last ticks again before the next picture.
//! - A [`Host`] gives the places of a game to those who come, and a [`Guest`] asks for one.
//! - The [`rehearsal`] plays a whole game over an invented bad network, the same way every time.
//!
//! Nothing here reads a clock or opens a connection: who calls says what time it is and carries the
//! packets, which may be lost, repeated or arrive in another order.

#![forbid(unsafe_code)]

mod apart;
mod client;
mod clock;
mod copy;
mod easing;
mod either;
mod greeting;
mod guest;
mod held;
mod host;
mod inputs;
mod link;
mod messages;
pub mod rehearsal;
mod server;
mod several;

pub use apart::{ApartClient, ApartServer};
pub use client::{Client, Settled};
pub use either::{AnyClient, AnyServer};
pub use greeting::{Key, Refusal};
pub use guest::Guest;
pub use host::Host;
pub use link::{Link, Weather};
pub use messages::{BadPacket, MAX_PACKET_BYTES};
pub use server::Server;
pub use several::{ServerCard, Shared};

use std::time::Duration;

/// A client that has heard nothing for longer than this stops and waits.
const LONGEST_GUESS: Duration = Duration::from_millis(500);
/// A player of whom nothing is heard for longer than this is not in the game until something is.
const LONGEST_SILENCE: Duration = Duration::from_secs(5);
/// How far back the server remembers what the players did, for those who come back.
const REMEMBERED: Duration = Duration::from_secs(30);

/// The ticks that fit in `time`, one at least.
fn ticks_in(time: Duration, ticks_per_second: u32) -> u64 {
    let ticks = time.as_micros().saturating_mul(u128::from(ticks_per_second)) / 1_000_000;
    u64::try_from(ticks).unwrap_or(u64::MAX).max(1)
}

/// When tick `tick` begins in a game that never stops, in microseconds.
fn begins_at(tick: u64, ticks_per_second: u32) -> i64 {
    let micros = i128::from(tick).saturating_mul(1_000_000);
    let micros = micros.checked_div(i128::from(ticks_per_second)).unwrap_or_default();
    i64::try_from(micros).unwrap_or(i64::MAX)
}

fn micros(time: Duration) -> i64 {
    i64::try_from(time.as_micros()).unwrap_or(i64::MAX)
}
