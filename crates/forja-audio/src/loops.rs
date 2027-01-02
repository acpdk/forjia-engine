use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use forja_schema::{Camera, SILENCE_DB, SoundLoop};
use kira::Decibels;
use kira::command::CommandWriter;
use kira::sound::Sound;
use kira::sound::static_sound::StaticSoundData;
use kira::track::{TrackBuilder, TrackHandle};
use serde::{Deserialize, Serialize};

use crate::bank::{LoopCue, LoopLayer};
use crate::head::Head;
use crate::loop_voice::{LoopParams, LoopVoice, SincTable};
use crate::path_filter::{PathLoss, PathModel};
use crate::place::{Placement, SoundSource};
use crate::voice::{Bus, Ready, samples_in};

/// Most recordings of loops heard at the same time; above it the loudest are.
pub const MAX_LOOP_VOICES: usize = 64;
/// One that is already heard is only replaced by one this much louder, or two that are about as loud
/// would take turns.
const PREFERENCE_DB: f32 = 3.0;
/// Those that fade out go on for a moment beside the new ones.
const MAX_WITH_ENDING: usize = 2 * MAX_LOOP_VOICES;
/// As in the mixer: more places than are ever used, because Kira stops the program without one.
const KIRA_CAPACITY: usize = 2 * MAX_WITH_ENDING;
/// Quick enough to follow the game and slow enough not to click.
const SHORTEST_CHANGE: f32 = 0.01;
const ENDING: f32 = 0.05;
/// Three octaves up or down; beyond that a recording is no longer itself.
const SLOWEST: f32 = 0.125;
const FASTEST: f32 = 8.0;
/// The golden ratio spreads any number of starts evenly.
const START_STEP: f64 = 0.618_033_988_749_895;

/// The sounds that last. Each tick says which there are, and this starts, changes and ends them.
pub(crate) struct Loops {
    track: TrackHandle,
    cues: BTreeMap<String, LoopCue>,
    playing: BTreeMap<Voice, Playing>,
    started: u64,
    pub group: Bus,
    path_model: PathModel,
    between: Arc<SincTable>,
    heard: BTreeMap<String, u64>,
    most_wanted: usize,
}

/// One recording of a loop of an entity.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Voice {
    sound: String,
    entity: String,
    layer: usize,
}

/// A loop that the rules give, with the place of its entity.
#[derive(Deserialize, Serialize)]
pub(crate) struct PlacedLoop<'a> {
    sound: &'a str,
    entity: &'a str,
    strength: f32,
    value: f32,
    source: Option<SoundSource>,
}

impl<'a> PlacedLoop<'a> {
    pub(crate) fn all(
        loops: &'a [SoundLoop],
        source_of: impl Fn(&str) -> Option<SoundSource>,
    ) -> Vec<Self> {
        let placed = loops.iter().map(|each| Self {
            sound: each.sound,
            entity: &each.entity,
            strength: each.strength,
            value: each.value,
            source: source_of(&each.entity),
        });
        placed.collect()
    }
}

/// A recording that is heard.
pub(crate) struct Playing {
    tone: CommandWriter<LoopParams>,
    side: Option<CommandWriter<f32>>,
    last: Heard,
}

/// How a recording sounds now.
#[derive(Clone, Copy)]
struct Heard {
    volume_db: f32,
    pan: f32,
    speed: f32,
    way: PathLoss,
}

impl Heard {
    /// The tone that it has `seconds` from now. In headphones the head makes its side.
    fn within(self, seconds: f32, for_headphones: bool) -> LoopParams {
        LoopParams {
            strength: Decibels(self.volume_db).as_amplitude(),
            pan: if for_headphones { 0.0 } else { self.pan },
            speed: self.speed,
            way: self.way,
            change: samples_in(seconds),
            is_last: false,
        }
    }
}

impl Loops {
    pub(crate) fn new(
        cues: BTreeMap<String, LoopCue>,
        parent: &mut TrackHandle,
        group: Bus,
        path_model: PathModel,
    ) -> Self {
        let track = parent.add_sub_track(TrackBuilder::new().sound_capacity(KIRA_CAPACITY));
        let Ok(track) = track else { unreachable!("the parent has room for this track") };
        let between = if cues.is_empty() { SincTable::none() } else { SincTable::new() };
        let heard = cues.keys().map(|name| (name.clone(), 0)).collect();
        Self {
            track,
            cues,
            playing: BTreeMap::new(),
            started: 0,
            group,
            path_model,
            between: Arc::new(between),
            heard,
            most_wanted: 0,
        }
    }

    pub(crate) fn heard(&self) -> &BTreeMap<String, u64> {
        &self.heard
    }

    pub(crate) fn most_wanted(&self) -> usize {
        self.most_wanted
    }

    pub(crate) fn set(&mut self, loops: &[PlacedLoop<'_>], camera: &Camera, seconds: f32) {
        let mut wanted: Vec<(Voice, Heard)> = self.wanted(loops, camera).into_iter().collect();
        self.most_wanted = self.most_wanted.max(wanted.len());
        if wanted.len() > MAX_LOOP_VOICES {
            let rank = |(voice, tone): &(Voice, Heard)| {
                let is_playing = self.playing.contains_key(voice);
                tone.volume_db + if is_playing { PREFERENCE_DB } else { 0.0 }
            };
            wanted.sort_by(|one, other| rank(other).total_cmp(&rank(one)));
            wanted.truncate(MAX_LOOP_VOICES);
        }
        self.end_all_but(&wanted);
        let change =
            if seconds.is_finite() { seconds.max(SHORTEST_CHANGE) } else { SHORTEST_CHANGE };
        for (voice, tone) in wanted {
            match self.playing.get_mut(&voice) {
                Some(playing) => {
                    playing.tone.write(tone.within(change, self.group.for_headphones));
                    if let Some(side) = &mut playing.side {
                        side.write(tone.pan);
                    }
                    playing.last = tone;
                }
                None => self.start(voice, tone),
            }
        }
        let names: BTreeSet<&str> = self.playing.keys().map(|voice| voice.sound.as_str()).collect();
        for name in names {
            if let Some(ticks) = self.heard.get_mut(name) {
                *ticks = ticks.saturating_add(1);
            }
        }
    }

    /// Every recording that can be heard. Of two loops with the same name and entity only the first
    /// counts.
    fn wanted(&self, loops: &[PlacedLoop<'_>], camera: &Camera) -> BTreeMap<Voice, Heard> {
        let (mut wanted, mut seen) = (BTreeMap::new(), BTreeSet::new());
        for each in loops {
            if !seen.insert((each.sound, each.entity)) {
                continue;
            }
            let Some(cue) = self.cues.get(each.sound) else { continue };
            let Placement { volume_db, pan, way } =
                Placement::of(each.source, camera, cue.fade, self.path_model);
            let volume_db = cue.volume_db + volume_db + decibels(each.strength).min(0.0);
            for (layer, gain, speed) in blend(&cue.layers, each.value) {
                let volume_db = volume_db + decibels(gain);
                // Something that is not a number is not heard.
                if volume_db > SILENCE_DB {
                    let (sound, entity) = (each.sound.to_string(), each.entity.to_string());
                    let voice = Voice { sound, entity, layer };
                    wanted.insert(voice, Heard { volume_db, pan, speed, way });
                }
            }
        }
        wanted
    }

    fn end_all_but(&mut self, wanted: &[(Voice, Heard)]) {
        let wanted: BTreeSet<&Voice> = wanted.iter().map(|(voice, _)| voice).collect();
        self.playing.retain(|voice, playing| {
            let goes_on = wanted.contains(voice);
            if !goes_on {
                let end = playing.last.within(ENDING, self.group.for_headphones);
                playing.tone.write(LoopParams { strength: 0.0, is_last: true, ..end });
            }
            goes_on
        });
    }

    /// Starts a recording, or leaves it for the next tick if too many are still ending.
    fn start(&mut self, voice: Voice, tone: Heard) {
        let layer = self.cues.get(&voice.sound).and_then(|cue| cue.layers.get(voice.layer));
        let Some(layer) = layer.filter(|_| self.track.num_sounds() < MAX_WITH_ENDING) else {
            return;
        };
        let start = start_of(&layer.data, self.started);
        let first = tone.within(SHORTEST_CHANGE, self.group.for_headphones);
        let frames = Arc::clone(&layer.data.frames);
        let (sound, writer) = LoopVoice::new(frames, start, first, &self.between, &self.group);
        let (sound, side): (Box<dyn Sound>, _) = if self.group.for_headphones {
            let (head, side) = Head::new(Box::new(sound), tone.pan);
            (Box::new(head), Some(side))
        } else {
            (Box::new(sound), None)
        };
        if self.track.play(Ready(sound)).is_ok() {
            self.started = self.started.saturating_add(1);
            self.playing.insert(voice, Playing { tone: writer, side, last: tone });
        }
    }
}

/// Each loop starts at another place of its file: two equal ones in step would sound like one that
/// is too loud and hollow.
fn start_of(data: &StaticSoundData, started: u64) -> usize {
    let frames = data.num_frames();
    let start = (started as f64 * START_STEP).fract() * frames as f64;
    (start as usize).min(frames.saturating_sub(1))
}

/// The recordings around `value`, each with its strength and speed. The strengths keep the power of
/// the sound the same all the way between two recordings.
fn blend(layers: &[LoopLayer], value: f32) -> impl Iterator<Item = (usize, f32, f32)> {
    let above = layers.iter().position(|layer| layer.at >= value).unwrap_or(layers.len());
    let below = above.checked_sub(1);
    let at = |index: Option<usize>| index.and_then(|index| Some((index, layers.get(index)?.at)));
    let (below, above) = (at(below), at(Some(above)));
    let way = match (below, above) {
        (Some((_, low)), Some((_, high))) => (value - low) / (high - low),
        (Some(_), None) => 0.0,
        (None, _) => 1.0,
    };
    let angle = way * FRAC_PI_2;
    let heard = [(below, angle.cos()), (above, angle.sin())];
    heard.into_iter().filter(move |_| !value.is_nan()).filter_map(move |(layer, gain)| {
        let (index, at) = layer?;
        Some((index, gain, (value / at).clamp(SLOWEST, FASTEST)))
    })
}

fn decibels(strength: f32) -> f32 {
    if strength > 0.0 { 20.0 * strength.log10() } else { f32::NEG_INFINITY }
}

#[cfg(test)]
#[path = "loops_tests.rs"]
mod tests;
