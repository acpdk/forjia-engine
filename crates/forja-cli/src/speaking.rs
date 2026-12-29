//! The speakers of a computer or a phone, whose thread shares the memory of the game. It reads the
//! clock only to measure how long mixing takes.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub(crate) use forja_audio::Mixer;
use forja_audio::{CHANNELS, SoundBank, Volumes};
use forja_platform::{PlatformError, Playback, SoundOutput, Speakers};
use forja_schema::SOUND_RATE;
use serde_json::{Value, json};

/// The mix, on its way to the speakers.
pub(crate) struct Speaking {
    pub(crate) mixer: Mixer,
    pub(crate) output: SoundOutput,
    pub(crate) playback: Playback,
    work: Arc<Work>,
}

/// How long the thread of the speakers takes to mix.
#[derive(Default)]
struct Work {
    slowest_ns: AtomicU64,
    late: AtomicU64,
}

impl Speaking {
    pub(crate) fn start(
        speakers: Speakers,
        bank: SoundBank,
        volumes: Volumes,
    ) -> Result<Self, PlatformError> {
        let (mixer, mut voices) = Mixer::new(bank, volumes);
        let work = Arc::new(Work::default());
        let measured = Arc::clone(&work);
        let (playback, output) = speakers.play(SOUND_RATE, move |samples| {
            let start = Instant::now();
            voices.fill(samples);
            measured.note(start.elapsed().as_nanos(), samples.len());
        })?;
        Ok(Self { mixer, output, playback, work })
    }

    /// The mixer already told the thread of the speakers.
    pub(crate) fn tell(&mut self) {}

    /// The mixer already knows how the mix goes.
    pub(crate) fn listen(&mut self) {}

    /// How many times the sound was late.
    pub(crate) fn late(&self) -> u64 {
        self.work.late.load(Ordering::Relaxed)
    }

    pub(crate) fn describe(&self) -> Value {
        json!({
            "slowest_mix_ms": self.work.slowest_ns.load(Ordering::Relaxed) as f64 / 1e6,
            "late_mixes": self.late(),
        })
    }
}

impl Work {
    fn note(&self, nanoseconds: u128, samples: usize) {
        let frames = samples.checked_div(CHANNELS).unwrap_or(0) as u128;
        let limit =
            frames.saturating_mul(1_000_000_000).checked_div(SOUND_RATE.into()).unwrap_or(0);
        let spent = u64::try_from(nanoseconds).unwrap_or(u64::MAX);
        self.slowest_ns.fetch_max(spent, Ordering::Relaxed);
        self.late.fetch_add(u64::from(nanoseconds > limit), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_a_mix_that_takes_longer_than_the_sound_it_makes() {
        let work = Work::default();
        work.note(2_600_000, 256);
        assert_eq!(work.late.load(Ordering::Relaxed), 0);
        work.note(2_700_000, 256);
        assert_eq!(work.late.load(Ordering::Relaxed), 1);
        assert_eq!(work.slowest_ns.load(Ordering::Relaxed), 2_700_000);
    }
}
