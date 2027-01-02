//! The speakers of a browser, whose thread mixes by itself and shares no memory with the game.

pub(crate) use forja_audio::FarMixer as Mixer;
use forja_audio::{SoundBank, Volumes};
use forja_platform::{PlatformError, Playback, SoundOutput, Speakers};
use forja_schema::SOUND_RATE;
use serde_json::{Value, json};

/// The game's side of the mix.
pub(crate) struct Speaking {
    pub(crate) mixer: Mixer,
    pub(crate) output: SoundOutput,
    pub(crate) playback: Playback,
}

impl Speaking {
    pub(crate) fn start(
        speakers: Speakers,
        bank: SoundBank,
        volumes: Volumes,
    ) -> Result<Self, PlatformError> {
        let (mixer, orders) = Mixer::new(bank, volumes);
        let (playback, output) = speakers.play(SOUND_RATE, orders)?;
        Ok(Self { mixer, output, playback })
    }

    /// Sends what the last tick told the mixer.
    pub(crate) fn tell(&mut self) {
        if let Some(orders) = self.mixer.take_orders() {
            self.playback.tell(&orders);
        }
    }

    /// Reads how the mix goes.
    pub(crate) fn listen(&mut self) {
        if let Some(report) = self.playback.report() {
            self.mixer.note(&report);
        }
    }

    /// How many times the sound was late, or 0 when the browser does not say it.
    pub(crate) fn late(&self) -> u64 {
        self.playback.cuts().unwrap_or(0)
    }

    /// The thread of the speakers has no clock to measure the mix with.
    pub(crate) fn describe(&self) -> Value {
        json!({
            "delay_ms": self.playback.report().map(|_| self.playback.delay() * 1e3),
            "late_mixes": self.playback.cuts(),
        })
    }
}
