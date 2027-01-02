use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::Arc;

use forja_schema::{Camera, MusicTrack, SILENCE_DB, SOUND_RATE, SoundLoop};
use kira::backend::{Backend, Renderer};
use kira::effect::Effect;
use kira::info::Info;
use kira::track::{MainTrackBuilder, TrackBuilder, TrackHandle};
use kira::{AudioManager, AudioManagerSettings, Capacities, Decibels, Frame};
use serde::{Deserialize, Serialize};

use crate::SoundBank;
use crate::ahead::Coming;
use crate::bank::Cue;
use crate::ducking::ducking;
use crate::limiter::{Limiter, LowestGain};
use crate::loops::{Loops, PlacedLoop};
use crate::music::{Music, count};
use crate::path_filter::PathModel;
use crate::place::{Placement, SoundSource};
use crate::rooms::{RoomBox, Rooms};
use crate::voice::{Bus, Ready};

/// The mix is stereo: each frame is a left sample and a right one.
pub const CHANNELS: usize = 2;
/// Most sounds of events at the same time; one more is not heard.
pub const MAX_VOICES: usize = 256;
/// Kira stops the program when all its places are taken and a sound starts just as another ends, so
/// it gets more than are ever used.
const KIRA_CAPACITY: usize = 2 * MAX_VOICES;

/// Starts the sounds of a game.
pub struct Mixer {
    effects: TrackHandle,
    pub(crate) loops: Loops,
    /// Nothing in a game without echoes, which sounds as if there were no such thing.
    rooms: Option<Rooms>,
    cues: BTreeMap<String, Cue>,
    played: BTreeMap<String, u64>,
    dropped: u64,
    group: Bus,
    path_model: PathModel,
    music: Music,
    music_heard: BTreeMap<String, u64>,
    lowest_gain: Arc<LowestGain>,
    /// The groups of sounds end with these.
    _music_track: TrackHandle,
    _manager: AudioManager<Handover>,
}

/// How loud the player wants each group, from 0 to 1. Half sounds about half as loud.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Volumes {
    /// The music.
    pub music: f32,
    /// Events and loops.
    pub effects: f32,
}

impl Default for Volumes {
    fn default() -> Self {
        Self { music: 1.0, effects: 1.0 }
    }
}

/// The sounds that are playing. It belongs to the thread that feeds the speakers.
pub struct Voices(Renderer);

impl Voices {
    /// Fills `samples`, left and right in turns, with the next stretch of the mix. It never waits,
    /// allocates or reads a file. A sound started before the call is heard from its first frame.
    pub fn fill(&mut self, samples: &mut [f32]) {
        self.0.on_start_processing();
        self.0.process(samples, CHANNELS as u16);
    }
}

impl Mixer {
    /// Prepares the mix. Nothing is heard until something is told.
    pub fn new(bank: SoundBank, volumes: Volumes) -> (Self, Voices) {
        let coming = Coming::new();
        let (limiter, lowest_gain) = Limiter::new(coming.clone());
        let mut main_track = MainTrackBuilder::new().sound_capacity(0);
        main_track.add_built_effect(Box::new(limiter));
        let capacities = Capacities {
            sub_track_capacity: 2,
            send_track_capacity: 0,
            clock_capacity: 0,
            modulator_capacity: 0,
            listener_capacity: 0,
        };
        let settings = AudioManagerSettings {
            capacities,
            main_track_builder: main_track,
            ..AudioManagerSettings::default()
        };
        let (mut manager, voices) = match AudioManager::<Handover>::new(settings) {
            Ok(mut manager) => match manager.backend_mut().0.take() {
                Some(renderer) => (manager, Voices(renderer)),
                None => unreachable!("`AudioManager::new` always starts its backend"),
            },
            Err(never) => match never {},
        };
        let mut music_track = TrackBuilder::new().sound_capacity(1).volume(decibels(volumes.music));
        let mut effects_track = TrackBuilder::new()
            .sound_capacity(KIRA_CAPACITY)
            .sub_track_capacity(1)
            .volume(decibels(volumes.effects));
        let rooms = (!bank.echoes.is_empty()).then(|| {
            let (echo, rooms) = Rooms::new(bank.echoes);
            effects_track.add_built_effect(Box::new(echo));
            rooms
        });
        let strength = |volume| Decibels(decibels(volume)).as_amplitude();
        // What nobody hears must not make the rest quieter.
        let heard = if bank.is_only_music { 0.0 } else { 1.0 };
        let group =
            Bus { coming, volume: heard * strength(volumes.effects), for_headphones: false };
        let music_strength = strength(volumes.music);
        if bank.music_ducking_db > 0.0 {
            let (sidechain, ducker) =
                ducking(strength(volumes.effects), music_strength, bank.music_ducking_db);
            effects_track.add_built_effect(Box::new(sidechain));
            music_track.add_built_effect(Box::new(ducker));
        }
        if bank.is_only_music {
            effects_track.add_built_effect(Box::new(Silent));
        }
        let tracks = (manager.add_sub_track(music_track), manager.add_sub_track(effects_track));
        let (Ok(mut music_track), Ok(mut effects)) = tracks else {
            unreachable!("the capacity is enough for both tracks")
        };
        let music_heard = bank.music.keys().map(|name| (name.clone(), 0)).collect();
        let (music, players) = Music::new(bank.music, group.coming.clone(), music_strength);
        let Ok(()) = music_track.play(players) else { unreachable!("the track has room for it") };
        let loops = Loops::new(bank.loops, &mut effects, group.clone(), bank.path_model);
        let played = bank.cues.keys().map(|kind| (kind.clone(), 0)).collect();
        let mixer = Self {
            effects,
            loops,
            rooms,
            cues: bank.cues,
            played,
            dropped: 0,
            group,
            path_model: bank.path_model,
            music,
            music_heard,
            lowest_gain,
            _music_track: music_track,
            _manager: manager,
        };
        (mixer, voices)
    }

    /// From now on each sound that starts reaches the ears as around a head, which is only right with
    /// headphones. The music does not change.
    pub fn use_headphones(&mut self) {
        self.group.for_headphones = true;
        self.loops.group.for_headphones = true;
    }

    /// Plays the sound of an event of this `kind`, if it has one, as heard from `camera`. Without
    /// a `source` it comes from the centre.
    pub fn play(&mut self, kind: &str, source: Option<SoundSource>, camera: &Camera) {
        let (Some(cue), Some(times)) = (self.cues.get(kind), self.played.get_mut(kind)) else {
            return;
        };
        let turn = times.checked_rem(cue.variants.len() as u64).unwrap_or(0) as usize;
        *times = times.saturating_add(1);
        let Placement { volume_db, pan, way } =
            Placement::of(source, camera, cue.fade, self.path_model);
        let volume_db = cue.volume_db + volume_db;
        let Some(sound) = cue.variants.get(turn).filter(|_| volume_db > SILENCE_DB) else {
            return;
        };
        let is_full = self.effects.num_sounds() >= MAX_VOICES;
        let data = sound.volume(volume_db);
        let ready = Ready::recording(data, pan, way, &self.group).filter(|_| !is_full);
        if ready.is_none_or(|ready| self.effects.play(ready).is_err()) {
            self.dropped = self.dropped.saturating_add(1);
        }
    }

    /// Makes `loops` the sounds that last, from now on. Each comes from the place of its entity,
    /// which `source_of` gives. It takes the `seconds` of a tick to reach what is new.
    pub fn set_loops(
        &mut self,
        loops: &[SoundLoop],
        source_of: impl Fn(&str) -> Option<SoundSource>,
        camera: &Camera,
        seconds: f32,
    ) {
        self.loops.set(&PlacedLoop::all(loops, source_of), camera, seconds);
    }

    /// Lets the events and the loops sound as in the smallest of `rooms` around the player that has an
    /// echo. Call it after each tick.
    pub fn hear_rooms<'a>(
        &mut self,
        rooms: impl IntoIterator<Item = RoomBox<'a>>,
        camera: &Camera,
    ) {
        if let Some(own) = &mut self.rooms {
            own.hear(rooms, camera);
        }
    }

    /// For how many ticks the echo of each room has been heard.
    pub fn echoes_heard(&self) -> &BTreeMap<String, u64> {
        static NONE: BTreeMap<String, u64> = BTreeMap::new();
        self.rooms.as_ref().map_or(&NONE, |rooms| &rooms.heard)
    }

    /// Makes `tracks` the music that plays, from now on.
    pub fn set_music(&mut self, tracks: &[MusicTrack<'_>]) {
        count(&mut self.music_heard, tracks);
        self.music.set(tracks);
    }

    /// For how many ticks each track of music has been heard.
    pub fn music_heard(&self) -> &BTreeMap<String, u64> {
        &self.music_heard
    }

    /// Whether [`SoundSource::occlusion`] is heard, so that a game does not look for it in vain.
    pub fn has_occlusion(&self) -> bool {
        self.path_model.occlusion
    }

    /// For how many ticks each loop has been heard.
    pub fn loops_heard(&self) -> &BTreeMap<String, u64> {
        self.loops.heard()
    }

    /// Most recordings of loops wanted at once; above [`crate::MAX_LOOP_VOICES`] the quietest were
    /// not heard.
    pub fn most_loop_voices(&self) -> usize {
        self.loops.most_wanted()
    }

    /// How many times each kind of event with a sound has happened.
    pub fn played(&self) -> &BTreeMap<String, u64> {
        &self.played
    }

    /// Sounds that were not heard because [`MAX_VOICES`] were playing.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Decibels taken away from the mix at its loudest moment so that it did not clip.
    pub fn limited_db(&self) -> f32 {
        self.lowest_gain.decibels()
    }
}

/// Only 0 is silent.
const FAINTEST_DB: f32 = SILENCE_DB + 1.0;

/// Hearing follows a power of the strength: ten decibels less sound half as loud.
fn decibels(volume: f32) -> f32 {
    let volume = volume.clamp(0.0, 1.0);
    if volume > 0.0 { (10.0 * volume.log2()).max(FAINTEST_DB) } else { SILENCE_DB }
}

/// Lets nothing through.
struct Silent;

impl Effect for Silent {
    fn process(&mut self, frames: &mut [Frame], _: f64, _: &Info) {
        frames.fill(Frame::ZERO);
    }
}

/// Keeps what Kira made for a sound card, so that any thread or file can ask for the mix.
struct Handover(Option<Renderer>);

impl Backend for Handover {
    type Settings = ();
    type Error = Infallible;

    fn setup((): (), _: usize) -> Result<(Self, u32), Infallible> {
        Ok((Self(None), SOUND_RATE))
    }

    fn start(&mut self, renderer: Renderer) -> Result<(), Infallible> {
        self.0 = Some(renderer);
        Ok(())
    }
}

#[cfg(test)]
#[path = "mixer_tests.rs"]
mod tests;
