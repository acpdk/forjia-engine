//! The music: one track at a time, with layers, and the change from one track to another.
//!
//! One sound of Kira plays all of it, so that the layers of a track can never lose the step, and a
//! change begins and ends with nothing to start or stop. The game only says what it wants, in one
//! number that the thread of the speakers reads.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use forja_schema::{Music, MusicCue, MusicLayer, SOUND_RATE, USUAL_MUSIC};
use kira::info::Info;
use kira::sound::static_sound::StaticSoundData;
use kira::sound::{Sound, SoundData};
use kira::{Decibels, Frame};

/// Quicker than this, a change would click.
const SHORTEST_CHANGE: f32 = 0.01;
/// What a layer takes to come or go completely when the tension jumps.
const LAYER_SECONDS: f32 = 1.0;
/// Places that no track has.
const SILENCE: u32 = u32::MAX;
const NOT_ASKED: u32 = u32::MAX - 1;

/// One piece of music, ready to play.
pub(crate) struct Track {
    /// The first is always heard, and the others by the tension.
    parts: Vec<Part>,
    volume: f32,
    /// What it takes to replace the one before, in seconds.
    fade: f32,
    resumes: bool,
    /// The next frame to play.
    at: usize,
    /// From silent, 0, to as recorded, 1.
    way: f32,
}

struct Part {
    frames: Arc<[Frame]>,
    layer: Option<MusicLayer>,
    way: f32,
}

impl Track {
    /// `load` gets the place of a file in the list of sounds and its path.
    pub(crate) fn new<'a>(
        place: &str,
        music: &'a Music,
        load: &mut impl FnMut(&str, &'a str) -> Option<StaticSoundData>,
    ) -> Option<Self> {
        let first = load(&format!("{place}.file"), &music.file);
        let layers = music.layers.iter().enumerate().filter_map(|(index, layer)| {
            let data = load(&format!("{place}.layers[{index}].file"), &layer.file)?;
            Some(Part { frames: data.frames, layer: Some(layer.clone()), way: 0.0 })
        });
        let layers: Vec<Part> = layers.collect();
        let first = Part { frames: first?.frames, layer: None, way: 1.0 };
        Some(Self {
            parts: std::iter::once(first).chain(layers).collect(),
            volume: Decibels(music.volume_db).as_amplitude(),
            fade: music.fade_s.max(SHORTEST_CHANGE),
            resumes: music.resumes,
            at: 0,
            way: 0.0,
        })
    }

    /// Prepares it to be heard again after it was silent.
    fn begin(&mut self, tension: f32) {
        if !self.resumes {
            self.at = 0;
        }
        self.parts.iter_mut().for_each(|part| part.way = part.wanted(tension));
    }

    /// Adds its next frames to `out`. A track that is leaving gets no `tension` and keeps its layers.
    fn add_to(&mut self, out: &mut [Frame], tension: Option<f32>, step: f32, layer_step: f32) {
        let before = self.way;
        self.way = moved(before, if tension.is_some() { 1.0 } else { 0.0 }, step);
        if before == 0.0 && self.way == 0.0 {
            return;
        }
        let (before, after) = (strength(before) * self.volume, strength(self.way) * self.volume);
        for part in &mut self.parts {
            let part_before = part.way;
            if let Some(tension) = tension {
                part.way = moved(part_before, part.wanted(tension), layer_step);
            }
            let from = before * strength(part_before);
            let to = after * strength(part.way);
            if from == 0.0 && to == 0.0 {
                continue;
            }
            let slope = (to - from) / out.len() as f32;
            let rest = part.frames.get(self.at..).unwrap_or_default();
            let frames = rest.iter().chain(part.frames.iter().cycle());
            for (index, (out, frame)) in out.iter_mut().zip(frames).enumerate() {
                let gain = from + slope * index as f32;
                out.left += frame.left * gain;
                out.right += frame.right * gain;
            }
        }
        let frames = self.parts.first().map_or(0, |part| part.frames.len());
        self.at = self.at.saturating_add(out.len()).checked_rem(frames).unwrap_or(0);
    }
}

impl Part {
    fn wanted(&self, tension: f32) -> f32 {
        self.layer.as_ref().map_or(1.0, |layer| layer.way(tension))
    }
}

/// `way` after going towards `end` by `step` at most.
fn moved(way: f32, end: f32, step: f32) -> f32 {
    if way < end { (way + step).min(end) } else { (way - step).max(end) }
}

/// Of two tracks of which one comes as the other goes, the power of both together stays the same.
fn strength(way: f32) -> f32 {
    (way * FRAC_PI_2).sin()
}

/// Tells the thread of the speakers which music is wanted.
#[derive(Default)]
pub(crate) struct Conductor {
    places: BTreeMap<String, u32>,
    wish: Arc<AtomicU64>,
}

impl Conductor {
    /// The track and its tension, or nothing for silence.
    pub(crate) fn ask(&self, cue: Option<(&str, f32)>) {
        let place = cue.and_then(|(track, _)| self.places.get(track)).copied().unwrap_or(SILENCE);
        let tension = cue.map_or(0.0, |(_, tension)| tension);
        let tension = if tension.is_nan() { 0.0 } else { tension.clamp(0.0, 1.0) };
        self.wish.store(packed(place, tension), Ordering::Relaxed);
    }
}

fn packed(place: u32, tension: f32) -> u64 {
    u64::from(place) << 32 | u64::from(tension.to_bits())
}

/// All the music of a game, which plays the track that is wanted and those that are leaving.
pub(crate) struct Players {
    tracks: Vec<Track>,
    wish: Arc<AtomicU64>,
    is_told: bool,
    has_played: bool,
    /// The place of the track that is wanted.
    wanted: u32,
    /// How much of the change from the last track is made in one frame.
    step: f32,
}

impl Players {
    /// The usual music, if there is any, is heard until `conductor` asks for another.
    pub(crate) fn new(music: BTreeMap<String, Track>, conductor: &mut Conductor) -> Self {
        conductor.places = music.keys().cloned().zip(0..).collect();
        conductor.wish.store(packed(NOT_ASKED, 0.0), Ordering::Relaxed);
        let wanted = conductor.places.get(USUAL_MUSIC).copied().unwrap_or(SILENCE);
        let mut tracks: Vec<Track> = music.into_values().collect();
        if let Some(track) = tracks.get_mut(wanted as usize) {
            track.begin(0.0);
        }
        let wish = Arc::clone(&conductor.wish);
        Self { tracks, wish, is_told: false, has_played: false, wanted, step: 1.0 }
    }

    fn change_to(&mut self, place: u32, tension: f32) {
        let leaving = self.tracks.get(self.wanted as usize).map(|track| track.fade);
        let coming = self.tracks.get_mut(place as usize);
        let fade = coming.as_ref().map(|track| track.fade).or(leaving);
        self.step = 1.0 / (fade.unwrap_or(SHORTEST_CHANGE) * SOUND_RATE as f32);
        if let Some(track) = coming.filter(|track| track.way == 0.0) {
            track.begin(tension);
        }
        self.wanted = place;
    }
}

impl Sound for Players {
    fn process(&mut self, out: &mut [Frame], _: f64, _: &Info<'_>) {
        out.fill(Frame::ZERO);
        let wish = self.wish.load(Ordering::Relaxed);
        let (place, tension) = ((wish >> 32) as u32, f32::from_bits(wish as u32));
        let is_first = !self.is_told && place != NOT_ASKED;
        if is_first && !self.has_played {
            self.wanted = SILENCE;
        }
        if place != NOT_ASKED && place != self.wanted {
            self.change_to(place, tension);
        }
        let frames = out.len() as f32;
        if let Some(track) = self.tracks.get_mut(self.wanted as usize).filter(|_| !self.has_played)
        {
            track.way = 1.0;
        }
        self.has_played = true;
        // The game starts with the music that its rules want, not with a change to it.
        let (step, layer_step) = if is_first {
            (1.0, 1.0)
        } else {
            (self.step * frames, frames / (LAYER_SECONDS * SOUND_RATE as f32))
        };
        self.is_told |= is_first;
        for (track, index) in self.tracks.iter_mut().zip(0..) {
            track.add_to(out, (index == self.wanted).then_some(tension), step, layer_step);
        }
    }

    fn finished(&self) -> bool {
        false
    }
}

impl SoundData for Players {
    type Error = Infallible;
    type Handle = ();

    fn into_sound(self) -> Result<(Box<dyn Sound>, ()), Infallible> {
        Ok((Box::new(self), ()))
    }
}

/// What the rules asked for, on the side of the game.
pub(crate) struct MusicAsked {
    last: Option<Option<MusicCue>>,
    tracks: BTreeMap<String, Asked>,
}

struct Asked {
    ticks: u64,
    layers: Vec<(MusicLayer, u64)>,
}

impl MusicAsked {
    pub(crate) fn new(music: &BTreeMap<String, Track>) -> Self {
        let tracks = music.iter().map(|(name, track)| {
            let layers = track.parts.iter().filter_map(|part| Some((part.layer.clone()?, 0)));
            (name.clone(), Asked { ticks: 0, layers: layers.collect() })
        });
        Self { last: None, tracks: tracks.collect() }
    }

    /// Counts one tick of `cue`. Whether the speakers must be told, which a game without music never
    /// needs.
    pub(crate) fn note(&mut self, cue: Option<MusicCue>) -> bool {
        if let Some(cue) = cue
            && let Some(asked) = self.tracks.get_mut(cue.track)
        {
            asked.ticks = asked.ticks.saturating_add(1);
            for (layer, ticks) in &mut asked.layers {
                *ticks = ticks.saturating_add(u64::from(layer.way(cue.tension) > 0.0));
            }
        }
        let is_new = self.last != Some(cue) && !self.tracks.is_empty();
        self.last = Some(cue);
        is_new
    }

    /// The ticks of each track by its name, and of each layer as `battle.layers[0]`.
    pub(crate) fn ticks(&self) -> BTreeMap<String, u64> {
        let all = self.tracks.iter().flat_map(|(name, asked)| {
            let layers = asked.layers.iter().enumerate();
            let layers =
                layers.map(move |(at, (_, ticks))| (format!("{name}.layers[{at}]"), *ticks));
            std::iter::once((name.clone(), asked.ticks)).chain(layers)
        });
        all.collect()
    }
}

#[cfg(test)]
#[path = "music_tests.rs"]
pub(crate) mod tests;
