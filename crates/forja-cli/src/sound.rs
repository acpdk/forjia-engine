//! Sound while a person plays. It reads the clock only to measure how long mixing takes.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use forja_audio::{CHANNELS, MAX_LOOP_VOICES, Mixer, Volumes};
use forja_core::{LEVEL_ENTERED, World};
#[cfg(target_arch = "wasm32")]
use forja_platform::Instant;
use forja_platform::{Platform, PlatformError, Playback, SoundOutput};
use forja_schema::{SOUND_RATE, SoundLoop};
use serde::Serialize;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::read_sounds;

/// The speakers, or why there is no sound. A game without sound goes on.
pub(crate) enum LiveSound {
    Silent { reason: Option<String> },
    Playing { mixer: Box<Mixer>, output: SoundOutput, work: Arc<Work>, playback: Playback },
}

/// How long the thread of the speakers takes to mix.
#[derive(Default)]
pub(crate) struct Work {
    slowest_ns: AtomicU64,
    late: AtomicU64,
}

impl LiveSound {
    pub(crate) fn silent() -> Self {
        Self::Silent { reason: None }
    }

    /// Reads the sounds, a mistake in them being an error, and starts the speakers if there are any.
    pub(crate) fn open(
        platform: &Platform,
        sounds: &str,
        volumes: Volumes,
        buffer_frames: u32,
    ) -> Result<Self, Envelope> {
        let (mixer, mut voices) = Mixer::new(read_sounds(sounds)?, volumes);
        let without = |error: PlatformError| Self::Silent { reason: Some(error.to_string()) };
        let speakers = match platform.speakers(buffer_frames) {
            Ok(speakers) => speakers,
            Err(error) => return Ok(without(error)),
        };
        let work = Arc::new(Work::default());
        let measured = Arc::clone(&work);
        let started = speakers.play(SOUND_RATE, move |samples| {
            let start = Instant::now();
            voices.fill(samples);
            measured.note(start.elapsed().as_nanos(), samples.len());
        });
        Ok(match started {
            Ok((playback, output)) => {
                Self::Playing { mixer: Box::new(mixer), output, work, playback }
            }
            Err(error) => without(error),
        })
    }

    /// Starts the sounds of the tick that was just played.
    pub(crate) fn play_events<S: Serialize>(&mut self, world: &World<S>) {
        if let Self::Playing { mixer, .. } = self {
            play_new_events(mixer, world);
        }
    }

    /// Makes `loops` the sounds that last.
    pub(crate) fn set_loops<S: Serialize>(
        &mut self,
        loops: &[SoundLoop],
        world: &World<S>,
        tick_seconds: f32,
    ) {
        if let Self::Playing { mixer, .. } = self {
            set_loops(mixer, loops, world, tick_seconds);
        }
    }

    /// Stops the sound where it is, or goes on from there. A device that refuses changes nothing
    /// else in the game.
    pub(crate) fn set_paused(&self, is_paused: bool) {
        if let Self::Playing { playback, .. } = self {
            _ = playback.set_paused(is_paused);
        }
    }

    pub(crate) fn describe(&self) -> Value {
        let Self::Playing { mixer, output, work, .. } = self else { return Value::Null };
        json!({
            "output": output,
            "buffer_ms": f64::from(output.buffer_frames) * 1_000.0 / f64::from(output.device_rate),
            "slowest_mix_ms": work.slowest_ns.load(Ordering::Relaxed) as f64 / 1e6,
            "late_mixes": work.late.load(Ordering::Relaxed),
            "mix": describe_mix(mixer),
        })
    }

    pub(crate) fn warnings(&self) -> Vec<String> {
        match self {
            Self::Silent { reason: None } => Vec::new(),
            Self::Silent { reason: Some(reason) } => {
                vec![format!("the game had no sound: {reason}; `listen` works without speakers")]
            }
            Self::Playing { mixer, work, .. } => {
                let late = work.late.load(Ordering::Relaxed);
                let late = (late > 0).then(|| {
                    format!("the sound was late {late} time(s); try a larger --sound-buffer")
                });
                late.into_iter().chain(warnings_of_limits(mixer)).collect()
            }
        }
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

/// Starts the sound of every event of the last tick.
pub(crate) fn play_new_events<S: Serialize>(mixer: &mut Mixer, world: &World<S>) {
    // Those before it were in the level left, whose camera is gone: they are heard as if they were near.
    let entered = world.new_events().position(|event| event.kind == LEVEL_ENTERED).unwrap_or(0);
    for (index, event) in world.new_events().enumerate() {
        let position = event.position.filter(|_| index >= entered);
        mixer.play(event.kind, position.map(Into::into), &world.camera);
    }
}

/// Makes `loops` the sounds that last, each at the place of its entity.
pub(crate) fn set_loops<S: Serialize>(
    mixer: &mut Mixer,
    loops: &[SoundLoop],
    world: &World<S>,
    tick_seconds: f32,
) {
    let position_of = |id: &str| world.bodies.get(id).map(|body| body.position.into());
    mixer.set_loops(loops, position_of, &world.camera, tick_seconds);
}

pub(crate) fn describe_mix(mixer: &Mixer) -> Value {
    json!({
        "played": mixer.played(),
        "loops_heard_ticks": mixer.loops_heard(),
        "dropped": mixer.dropped(),
        "limited_db": mixer.limited_db(),
    })
}

/// What was not heard because there was too much at once.
pub(crate) fn warnings_of_limits(mixer: &Mixer) -> impl Iterator<Item = String> {
    let (dropped, loops) = (mixer.dropped(), mixer.most_loop_voices());
    let dropped = (dropped > 0).then(|| {
        format!(
            "{dropped} sound(s) were not heard: {} were already playing",
            forja_audio::MAX_VOICES
        )
    });
    let loops = (loops > MAX_LOOP_VOICES).then(|| {
        format!(
            "only the {MAX_LOOP_VOICES} loudest recordings of loops were heard of {loops}; a \
             `fade` leaves out the far ones"
        )
    });
    dropped.into_iter().chain(loops)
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
