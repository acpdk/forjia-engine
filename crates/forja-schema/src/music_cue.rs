use serde::Serialize;

use crate::USUAL_MUSIC;

/// The music that the rules want now. Another one than before replaces it little by little.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MusicCue {
    /// Its name in `tracks` of the sounds file, or `music` for the one in `music`. With any other
    /// name nothing is heard.
    pub track: &'static str,
    /// How tense the game is, from 0 to 1, which brings and takes away the layers of the track.
    pub tension: f32,
}

impl Default for MusicCue {
    /// The one in `music`, calm.
    fn default() -> Self {
        Self { track: USUAL_MUSIC, tension: 0.0 }
    }
}
