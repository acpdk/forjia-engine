use forja_audio::{CHANNELS, Mixer, Voices, Volumes};
use forja_core::World;
use forja_schema::{MusicTrack, SOUND_RATE, SoundLoop};
use serde::Serialize;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::read_sounds;
use crate::listen::samples_at;
use crate::sound::{play_new_events, set_loops};

/// Samples of both channels in one look at the sound: 50 ms.
const WINDOW: usize = SOUND_RATE as usize / 20 * CHANNELS;
/// Looks at the sound in one second.
const WINDOWS_PER_SECOND: f64 = 20.0;
/// The quietest peak that counts as heard, of 1.
const AUDIBLE: f32 = 0.01;
/// A shorter silence does not end a sound: 0.5 s.
const WINDOWS_OF_GAP: u64 = 10;

/// The mix that a player would hear, measured and thrown away.
pub(super) struct Heard {
    mixer: Mixer,
    voices: Voices,
    /// Samples mixed and not yet measured, less than a window.
    waiting: Vec<f32>,
    mixed: usize,
    windows: u64,
    audible: u64,
    last_audible: Option<u64>,
    stretch_start: u64,
    longest: u64,
    peak: f32,
    max_peak: f32,
}

impl Heard {
    pub(super) fn open(sounds: &str) -> Result<Self, Envelope> {
        let (mixer, voices) = Mixer::new(read_sounds(sounds)?, Volumes::default());
        Ok(Self {
            mixer,
            voices,
            waiting: Vec::new(),
            mixed: 0,
            windows: 0,
            audible: 0,
            last_audible: None,
            stretch_start: 0,
            longest: 0,
            peak: 0.0,
            max_peak: 0.0,
        })
    }

    /// Mixes until `tick` and then starts the sounds of the tick, as `listen` does.
    pub(super) fn tick<S: Serialize>(
        &mut self,
        tick: u64,
        goes_on: bool,
        world: &World<S>,
        (loops, music): (&[SoundLoop], &[MusicTrack<'_>]),
        ticks_per_second: u32,
    ) {
        let until = samples_at(tick, ticks_per_second);
        let new = until.saturating_sub(self.mixed);
        self.mixed = until;
        let filled = self.waiting.len();
        self.waiting.resize(filled.saturating_add(new), 0.0);
        if let Some(new) = self.waiting.get_mut(filled..) {
            self.voices.fill(new);
        }
        if goes_on {
            play_new_events(&mut self.mixer, world);
        }
        self.mixer.set_music(music);
        set_loops(&mut self.mixer, loops, world, 1.0 / ticks_per_second as f32);
        while self.waiting.len() >= WINDOW {
            let peak = self.waiting.drain(..WINDOW).fold(0.0_f32, |peak, it| peak.max(it.abs()));
            self.measure(peak);
        }
    }

    fn measure(&mut self, peak: f32) {
        self.peak = peak;
        self.max_peak = self.max_peak.max(peak);
        let now = self.windows;
        self.windows = now.saturating_add(1);
        if peak < AUDIBLE {
            return;
        }
        self.audible = self.audible.saturating_add(1);
        if self.last_audible.is_none_or(|last| now.saturating_sub(last) > WINDOWS_OF_GAP) {
            self.stretch_start = now;
        }
        self.last_audible = Some(now);
        self.longest = self.longest.max(self.windows.saturating_sub(self.stretch_start));
    }

    pub(super) fn describe(&self) -> Value {
        let seconds = |windows: u64| windows as f64 / WINDOWS_PER_SECOND;
        json!({
            "measured": true,
            "peak": self.peak,
            "max_peak": self.max_peak,
            "audible_s": seconds(self.audible),
            "longest_s": seconds(self.longest),
            "sources": 1,
            "wall": seconds(self.windows),
        })
    }
}
