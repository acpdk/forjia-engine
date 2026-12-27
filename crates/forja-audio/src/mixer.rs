use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::Arc;

use forja_schema::{Camera, SILENCE_DB, SOUND_RATE};
use kira::backend::{Backend, Renderer};
use kira::track::MainTrackBuilder;
use kira::{AudioManager, AudioManagerSettings, Capacities};

use crate::SoundBank;
use crate::limiter::{Limiter, LowestGain};
use crate::place::{Placement, place};

/// The mix is stereo: each frame is a left sample and a right one.
pub const CHANNELS: usize = 2;
/// Most sounds at the same time, music included; one more is not heard.
pub const MAX_VOICES: usize = 256;
/// Kira stops the program when all its places are taken and a sound starts just as another ends, so
/// it gets more than are ever used.
const KIRA_CAPACITY: usize = 2 * MAX_VOICES;

/// Starts the sounds of a game.
pub struct Mixer {
    manager: AudioManager<Handover>,
    bank: SoundBank,
    played: BTreeMap<String, u64>,
    dropped: u64,
    lowest_gain: Arc<LowestGain>,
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
    /// Prepares the mix, with the music already started.
    pub fn new(bank: SoundBank) -> (Self, Voices) {
        let (limiter, lowest_gain) = Limiter::new();
        let mut main_track = MainTrackBuilder::new().sound_capacity(KIRA_CAPACITY);
        main_track.add_built_effect(Box::new(limiter));
        let unused = Capacities {
            sub_track_capacity: 0,
            send_track_capacity: 0,
            clock_capacity: 0,
            modulator_capacity: 0,
            listener_capacity: 0,
        };
        let settings = AudioManagerSettings {
            capacities: unused,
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
        let mut dropped = 0_u64;
        if let Some(music) = &bank.music {
            dropped = u64::from(manager.play(music.clone()).is_err());
        }
        let played = bank.cues.keys().map(|kind| (kind.clone(), 0)).collect();
        (Self { manager, bank, played, dropped, lowest_gain }, voices)
    }

    /// Plays the sound of an event of this `kind`, if it has one, as heard from `camera`. Without
    /// a `position` it comes from the centre.
    pub fn play(&mut self, kind: &str, position: Option<[f32; 3]>, camera: &Camera) {
        let (Some(cue), Some(times)) = (self.bank.cues.get(kind), self.played.get_mut(kind)) else {
            return;
        };
        let turn = times.checked_rem(cue.variants.len() as u64).unwrap_or(0) as usize;
        *times = times.saturating_add(1);
        let Placement { volume_db, pan } = position
            .map_or(Placement { volume_db: 0.0, pan: 0.0 }, |at| place(camera, at, cue.fade));
        let volume_db = cue.volume_db + volume_db;
        let Some(sound) = cue.variants.get(turn).filter(|_| volume_db > SILENCE_DB) else {
            return;
        };
        let is_full = self.manager.main_track().num_sounds() >= MAX_VOICES;
        if is_full || self.manager.play(sound.volume(volume_db).panning(pan)).is_err() {
            self.dropped = self.dropped.saturating_add(1);
        }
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
