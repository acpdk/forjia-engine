//! Sound while a person plays.

use std::collections::BTreeMap;

use forja_audio::{MAX_LOOP_VOICES, RoomBox, SoundSource, Volumes, ear_of};
use forja_core::{LEVEL_ENTERED, Ray, Vec3, World};
use forja_platform::Platform;
use forja_schema::{MusicTrack, SoundLoop};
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
        for_headphones: bool,
        buffer_frames: Option<u32>,
    ) -> Result<Self, Envelope> {
        let bank = read_sounds(sounds)?;
        let started = platform
            .speakers(buffer_frames)
            .and_then(|speakers| Speaking::start(speakers, bank, volumes));
        Ok(match started {
            Ok(mut speaking) => {
                if for_headphones {
                    speaking.mixer.use_headphones();
                }
                Self::Playing(Box::new(speaking))
            }
            Err(error) => Self::Silent { reason: Some(error.to_string()) },
        })
    }

    /// Starts the sounds of the tick that was just played.
    pub(crate) fn play_events<S: Serialize>(&mut self, world: &World<S>) {
        if let Self::Playing(speaking) = self {
            play_new_events(&mut speaking.mixer, world);
        }
    }

    /// Makes `tracks` the music that plays.
    pub(crate) fn set_music(&mut self, tracks: &[MusicTrack<'_>]) {
        if let Self::Playing(speaking) = self {
            speaking.mixer.set_music(tracks);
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
        let source = position.map(|at| source(mixer, world, &event.entity, at));
        mixer.play(event.kind, source, &world.camera);
    }
}

/// Makes `loops` the sounds that last, each at the place of its entity, and finds the room around.
pub(crate) fn set_loops<S: Serialize>(
    mixer: &mut Mixer,
    loops: &[SoundLoop],
    world: &World<S>,
    tick_seconds: f32,
) {
    let sources = loops.iter().filter_map(|each| {
        let body = world.bodies.get(&each.entity)?;
        Some((each.entity.as_str(), source(mixer, world, &each.entity, body.position)))
    });
    let sources: BTreeMap<&str, SoundSource> = sources.collect();
    mixer.set_loops(loops, |id| sources.get(id).copied(), &world.camera, tick_seconds);
    let rooms = world.bodies.iter().filter(|(_, body)| body.room).map(|(name, body)| RoomBox {
        name,
        position: body.position.into(),
        size: body.size.into(),
        axes: [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| (body.rotation * axis).into()),
    });
    mixer.hear_rooms(rooms, &world.camera);
}

/// Where something sounds, and how much of the way to the player is covered if the game hears that.
fn source<S: Serialize>(
    mixer: &Mixer,
    world: &World<S>,
    entity: &str,
    position: Vec3,
) -> SoundSource {
    let occlusion = if mixer.has_occlusion() { occlusion_of(world, entity, position) } else { 0.0 };
    SoundSource { position: position.into(), occlusion }
}

/// The share of the looks from the player to `position` that something solid stops: one at it, and one at
/// each side and above, so that a sound gets clear little by little behind a corner.
fn occlusion_of<S: Serialize>(world: &World<S>, entity: &str, position: Vec3) -> f32 {
    /// How far beside it the other looks go, in metres.
    const BESIDE: f32 = 0.7;
    let ear = Vec3::from(ear_of(&world.camera));
    let way = position - ear;
    let side = way.cross(Vec3::Y).normalize_or_zero() * BESIDE;
    let is_covered = |to: Vec3| {
        let look = |ignored: &str| {
            let ray = Ray { from: ear, direction: to - ear, length: ear.distance(to) };
            world.cast_ray(&ray, ignored)
        };
        // The player hears from inside its own body.
        let hit =
            look("").and_then(|hit| if hit.distance > 0.0 { Some(hit) } else { look(&hit.entity) });
        hit.is_some_and(|hit| hit.entity != entity)
    };
    let looks = [(position, 0.4), (position + side, 0.2), (position - side, 0.2)];
    let looks = looks.into_iter().chain([(position + Vec3::Y * BESIDE, 0.2)]);
    looks.filter(|(to, _)| is_covered(*to)).map(|(_, share)| share).sum()
}

pub(crate) fn describe_mix(mixer: &Mixer) -> Value {
    json!({
        "played": mixer.played(),
        "loops_heard_ticks": mixer.loops_heard(),
        "echoes_heard_ticks": mixer.echoes_heard(),
        "music_heard_ticks": mixer.music_heard(),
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
