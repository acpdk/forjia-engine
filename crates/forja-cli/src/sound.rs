//! Sound while a person plays.

use forja_audio::{MAX_LOOP_VOICES, Volumes};
use forja_core::{LEVEL_ENTERED, World};
use forja_platform::Platform;
use forja_schema::{MusicCue, SoundLoop};
use serde::Serialize;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::read_sounds;
use crate::speaking::{Mixer, Speaking};

/// The speakers, or why there is no sound. A game without sound goes on.
pub(crate) enum LiveSound {
    Silent { reason: Option<String> },
    Playing(Box<Speaking>),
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
        buffer_frames: Option<u32>,
    ) -> Result<Self, Envelope> {
        let bank = read_sounds(sounds)?;
        let started = platform
            .speakers(buffer_frames)
            .and_then(|speakers| Speaking::start(speakers, bank, volumes));
        Ok(match started {
            Ok(speaking) => Self::Playing(Box::new(speaking)),
            Err(error) => Self::Silent { reason: Some(error.to_string()) },
        })
    }

    /// Starts the sounds of the tick that was just played.
    pub(crate) fn play_events<S: Serialize>(&mut self, world: &World<S>) {
        if let Self::Playing(speaking) = self {
            play_new_events(&mut speaking.mixer, world);
        }
    }

    /// Makes this the music. Before the first tick it is told at once, so that no other is heard.
    pub(crate) fn set_music(&mut self, cue: Option<MusicCue>, is_first: bool) {
        if let Self::Playing(speaking) = self {
            speaking.mixer.set_music(cue);
            if is_first {
                speaking.tell();
            }
        }
    }

    /// Makes `loops` the sounds that last. It is the last thing that a tick says to the speakers.
    pub(crate) fn set_loops<S: Serialize>(
        &mut self,
        loops: &[SoundLoop],
        world: &World<S>,
        tick_seconds: f32,
    ) {
        if let Self::Playing(speaking) = self {
            set_loops(&mut speaking.mixer, loops, world, tick_seconds);
            speaking.tell();
        }
    }

    /// Stops the sound where it is, or goes on from there. A device that refuses changes nothing
    /// else in the game.
    pub(crate) fn set_paused(&self, is_paused: bool) {
        if let Self::Playing(speaking) = self {
            _ = speaking.playback.set_paused(is_paused);
        }
    }

    pub(crate) fn describe(&mut self) -> Value {
        let Self::Playing(speaking) = self else { return Value::Null };
        speaking.listen();
        let mut described = speaking.describe();
        let output = &speaking.output;
        let buffer_ms = f64::from(output.buffer_frames) * 1_000.0 / f64::from(output.device_rate);
        if let Value::Object(fields) = &mut described {
            fields.insert("output".to_string(), json!(output));
            fields.insert("buffer_ms".to_string(), json!(buffer_ms));
            fields.insert("mix".to_string(), describe_mix(&speaking.mixer));
        }
        described
    }

    pub(crate) fn warnings(&self) -> Vec<String> {
        match self {
            Self::Silent { reason: None } => Vec::new(),
            Self::Silent { reason: Some(reason) } => {
                vec![format!("the game had no sound: {reason}; `listen` works without speakers")]
            }
            Self::Playing(speaking) => {
                let late = speaking.late();
                let late = (late > 0).then(|| {
                    format!("the sound was late {late} time(s); try a larger --sound-buffer")
                });
                late.into_iter().chain(warnings_of_limits(&speaking.mixer)).collect()
            }
        }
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
        "music_asked_ticks": mixer.music_asked(),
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
