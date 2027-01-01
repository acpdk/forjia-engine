use serde::{Deserialize, Serialize};

use crate::USUAL_MUSIC;

/// A track of music that is playing now. It starts when the rules begin to give it, and ends when they
/// stop.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct MusicTrack<'a> {
    /// Its name in `tracks` of the sounds file, or `music` for the one in `music`. Only the first of
    /// two with the same name counts.
    pub track: &'a str,
    /// How strong it is: 1 is as recorded. At 0 it goes on in silence.
    pub volume: f32,
    /// What it takes to reach a new `volume`, and to fade out when it is no longer given.
    pub seconds: f32,
}

impl Default for MusicTrack<'_> {
    /// The one in `music`, as recorded and at once.
    fn default() -> Self {
        Self { track: USUAL_MUSIC, volume: 1.0, seconds: 0.0 }
    }
}
