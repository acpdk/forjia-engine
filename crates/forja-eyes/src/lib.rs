//! What an agent sees of a level. An agent reads numbers without effort and sees sizes, gaps and depth
//! badly, so nothing here looks like what a person needs: the level is told as the few rules that it
//! follows, found by the engine, and as what breaks them, with the numbers that would mend it.
#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::disallowed_methods,
    reason = "no game runs this crate and nothing here changes one"
)]

mod alarm;
mod contacts;
mod letters;
mod lineup;
mod motion;
mod rules;
mod tell;
mod thing;

pub use alarm::{Alarm, Level, see_change};
pub use lineup::{Lineup, line_up};
pub use motion::{Moment, Walk};
pub use tell::{Seen, see};
pub use thing::Thing;
