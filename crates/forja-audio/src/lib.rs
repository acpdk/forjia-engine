//! What a game sounds like: decodes the files, places each sound and mixes them all in stereo.
//!
//! [`SoundBank`] has every sound in memory at the rate of the mix, so that playing one never
//! reads a file nor converts anything. [`Mixer`] stays with the game and starts sounds;
//! [`Voices`] goes to the thread of the output and fills its buffers without waiting or
//! allocating. The same two parts write a file when there are no speakers.
//!
//! Where the thread of the output shares no memory with the game, as in a browser, that thread has a
//! [`Station`] with both parts, and the game tells it what to play with a [`FarMixer`].
//!
//! Sound is made after the simulation and never read by it, so its numbers may differ in the last
//! bits between systems without changing a game.

#![forbid(unsafe_code)]
#![allow(clippy::disallowed_methods, reason = "nothing here goes back to the simulation")]

mod ahead;
mod analysis;
mod bank;
mod ducking;
mod echo;
mod far;
mod head;
mod limiter;
mod loop_voice;
mod loops;
mod mixer;
mod music;
mod path_filter;
mod place;
mod rooms;
mod voice;

pub use analysis::{BandLevels, Loudness, MaskedEvent, Part, loudness, masked_events};
pub use bank::{MAX_SOUND_SECONDS, SoundBank};
pub use far::{FarMixer, Orders, Station};
pub use loops::MAX_LOOP_VOICES;
pub use mixer::{CHANNELS, MAX_VOICES, Mixer, Voices, Volumes};
pub use place::{SoundSource, ear_of};
pub use rooms::RoomBox;
