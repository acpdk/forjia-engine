//! What an ear would notice in a mix, in numbers, for a reader that cannot listen: how loud it is, which
//! sounds nobody hears because others cover them, and what is wrong with a recording.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;

use forja_schema::{Diagnostic, SOUND_RATE, USUAL_MUSIC};
use kira::Frame;

use crate::bank::{Cue, SoundBank};
use crate::loop_voice::SincTable;

/// BandLevels of half an octave from 45 waves per second to 16,000, about as an ear tells tones apart.
const BANDS: usize = 18;
const LOWEST: f32 = 45.0;
/// How wide each band is: the inverse of its sharpness.
const WIDTH: f32 = 0.35;
/// Samples of each look at the bands: 1/40 of a second.
const LOOK: usize = SOUND_RATE as usize / 40;
/// Looks of a sound that decide whether it was noticed: its first 0.3 seconds.
const NOTICED_IN: usize = 12;
/// A sound this many decibels under the others in its best band is covered: what noise hides.
const COVERED_DB: f32 = -5.0;
/// What a loud tone covers in the next band above, in decibels under itself.
const SPREAD: f32 = 0.05;
/// Weakest power in a band that is heard at all: 70 decibels under the loudest.
const FAINT: f32 = 1e-7;

/// A mix as the ear gets it, look by look.
#[derive(Default)]
pub struct BandLevels {
    filters: Vec<Filter>,
    looks: Vec<[f32; BANDS]>,
    sum: [f32; BANDS],
    count: usize,
}

#[derive(Clone, Copy, Default)]
struct Filter {
    g: f32,
    low: Frame,
    band: Frame,
}

impl Filter {
    fn next(&mut self, frame: Frame) -> Frame {
        let scale = 1.0 / (1.0 + self.g * (self.g + WIDTH));
        let band = (self.band + (frame - self.low) * self.g) * scale;
        let low = self.low + band * self.g;
        self.band = band * 2.0 - self.band;
        self.low = low * 2.0 - self.low;
        band * WIDTH
    }
}

impl BandLevels {
    /// For a sound that has been silent for this many frames.
    pub fn after(frames: usize) -> Self {
        Self { looks: vec![[0.0; BANDS]; frames / LOOK], count: frames % LOOK, ..Self::default() }
    }

    /// Hears more of the mix, left and right in turns.
    pub fn hear(&mut self, samples: &[f32]) {
        if self.filters.is_empty() {
            let filter = |band: usize| {
                let centre = LOWEST * 2.0_f32.powf(band as f32 / 2.0);
                let g = (std::f32::consts::PI * centre / SOUND_RATE as f32).tan();
                Filter { g, ..Filter::default() }
            };
            self.filters = (0..BANDS).map(filter).collect();
        }
        let is_silent = |filter: &Filter| filter.low == Frame::ZERO && filter.band == Frame::ZERO;
        if samples.iter().all(|sample| *sample == 0.0) && self.filters.iter().all(is_silent) {
            self.count += samples.len() / 2;
            while self.count >= LOOK {
                self.looks.push(self.sum.map(|sum| sum / LOOK as f32));
                (self.sum, self.count) = ([0.0; BANDS], self.count - LOOK);
            }
            return;
        }
        for both in samples.as_chunks::<2>().0 {
            let frame = Frame::new(both[0], both[1]);
            for (filter, sum) in self.filters.iter_mut().zip(&mut self.sum) {
                let part = filter.next(frame);
                *sum += part.left * part.left + part.right * part.right;
            }
            self.count += 1;
            if self.count == LOOK {
                self.looks.push(self.sum.map(|sum| sum / LOOK as f32));
                (self.sum, self.count) = ([0.0; BANDS], 0);
                for filter in &mut self.filters {
                    let is_faint = |it: Frame| it.left.abs().max(it.right.abs()) < 1e-15;
                    if is_faint(filter.low) && is_faint(filter.band) {
                        (filter.low, filter.band) = (Frame::ZERO, Frame::ZERO);
                    }
                }
            }
        }
    }

    /// How far above the `others` a sound that starts at `frame` gets in the band where it is best
    /// heard, in decibels; nothing when it is too faint by itself. `others` does not include it.
    pub fn margin(&self, others: &[&BandLevels], frame: usize) -> Option<f32> {
        let first = frame / LOOK;
        let looks = self.looks.iter().enumerate().skip(first).take(NOTICED_IN);
        let margins = looks.flat_map(|(at, own)| {
            let mut rest = [0.0_f32; BANDS];
            for other in others.iter().filter_map(|it| it.looks.get(at)) {
                rest.iter_mut().zip(other).for_each(|(rest, power)| *rest += power);
            }
            (0..BANDS).filter(|band| own[*band] > FAINT).map(move |band| {
                let below = band.checked_sub(1).map_or(0.0, |below| rest[below] * SPREAD);
                10.0 * (own[band] / rest[band].max(below).max(FAINT)).log10()
            })
        });
        margins.max_by(f32::total_cmp)
    }

    /// Whether a sound with this margin is lost among the others.
    pub fn is_masked(margin: Option<f32>) -> bool {
        margin.is_none_or(|margin| margin < COVERED_DB)
    }
}

/// How loud a mix is, as studios measure it (ITU-R BS.1770 and EBU R 128).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    /// Of the whole, without its silences, in LUFS.
    pub integrated: f32,
    /// Of its loudest 0.4 seconds, in LUFS.
    pub max_momentary: f32,
    /// Its highest point, also between two samples, in decibels under the most that can be played.
    pub true_peak_db: f32,
}

/// Measures `samples`, left and right in turns. Nothing for silence or less than 0.4 seconds.
pub fn loudness(samples: &[f32]) -> Option<Loudness> {
    const STEP: usize = SOUND_RATE as usize / 10;
    let mut filters = [[[0.0_f64; 2]; 2]; 2];
    let steps = samples.as_chunks::<{ 2 * STEP }>().0.iter().map(|step| {
        let mut sum = 0.0;
        for both in step.as_chunks::<2>().0 {
            for (sample, [head, low]) in both.iter().zip(&mut filters) {
                // The two filters that the standard gives for 48 kHz: the head, and little bass.
                let sample = biquad(
                    head,
                    f64::from(*sample),
                    [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85],
                    [-1.690_659_293_182_41, 0.732_480_774_215_85],
                );
                let sample = biquad(
                    low,
                    sample,
                    [1.0, -2.0, 1.0],
                    [-1.990_047_454_833_98, 0.990_072_250_366_21],
                );
                sum += sample * sample;
            }
        }
        sum / STEP as f64
    });
    let steps: Vec<f64> = steps.collect();
    let blocks: Vec<f64> = steps.windows(4).map(|four| four.iter().sum::<f64>() / 4.0).collect();
    let mean_above = |least: f64| {
        let loud = blocks.iter().filter(|block| in_lufs(**block) > least);
        let (sum, count) = loud.fold((0.0, 0_u32), |(sum, count), it| (sum + it, count + 1));
        (count > 0).then(|| sum / f64::from(count))
    };
    let whole = in_lufs(mean_above(in_lufs(mean_above(-70.0)?) - 10.0)?);
    let loudest = in_lufs(blocks.iter().copied().fold(0.0, f64::max));
    let peak_db = 20.0 * highest_point(samples).log10();
    Some(Loudness {
        integrated: whole as f32,
        max_momentary: loudest as f32,
        true_peak_db: peak_db,
    })
}

fn in_lufs(power: f64) -> f64 {
    -0.691 + 10.0 * power.log10()
}

fn biquad(kept: &mut [f64; 2], sample: f64, b: [f64; 3], a: [f64; 2]) -> f64 {
    let out = b[0] * sample + kept[0];
    kept[0] = b[1] * sample - a[0] * out + kept[1];
    kept[1] = b[2] * sample - a[1] * out;
    out
}

/// The highest of the wave, looking at three places between each two samples where it is high.
fn highest_point(samples: &[f32]) -> f32 {
    let frames: Vec<Frame> =
        samples.as_chunks::<2>().0.iter().map(|both| Frame::new(both[0], both[1])).collect();
    let height = |frame: &Frame| frame.left.abs().max(frame.right.abs());
    let sampled = frames.iter().map(height).fold(0.0, f32::max);
    let between = SincTable::new();
    let near = frames.iter().enumerate().filter(|(_, frame)| height(frame) > sampled * 0.6);
    let places = near.flat_map(|(index, _)| {
        let before = index.checked_sub(1).unwrap_or(index);
        [before, index]
            .map(|whole| [0.25, 0.5, 0.75].map(|part| between.exact(&frames, whole, part)))
    });
    places.flatten().map(|frame| height(&frame)).fold(sampled, f32::max)
}

impl SoundBank {
    /// Only the music, the event or the loop with this name, to know what each adds to the mix.
    pub fn alone(&self, part: Part<'_>) -> Self {
        let mut alone =
            Self { echoes: self.echoes.clone(), path_model: self.path_model, ..Self::default() };
        match part {
            // The music gives way to the rest, so the rest is there, but not heard.
            Part::Music => alone = Self { is_only_music: true, ..self.clone() },
            Part::Event(kind) => {
                let cue = self.cues.get(kind).map(|cue| (kind.to_string(), cue.clone()));
                alone.cues.extend(cue);
            }
            Part::Loops => alone.loops.clone_from(&self.loops),
        }
        alone
    }

    /// Whether events of this kind have a sound.
    pub fn has_event(&self, kind: &str) -> bool {
        self.cues.contains_key(kind)
    }

    /// What is wrong with each recording, whatever the game: silence before it that makes it late, an
    /// abrupt start or end that clicks, a seam in what repeats, and tops that were cut off.
    pub fn flaws(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        for (kind, Cue { variants, .. }) in &self.cues {
            for (index, data) in variants.iter().enumerate() {
                let place = format!("events.{kind}.files[{index}]");
                found.extend(late(&place, &data.frames));
                found.extend(abrupt(&place, &data.frames));
                found.extend(cut_off(&place, &data.frames));
            }
        }
        let layers = self.loops.iter().flat_map(|(name, cue)| {
            let layers = cue.layers.iter().enumerate();
            layers.map(move |(index, it)| {
                (format!("loops.{name}.layers[{index}].file"), &it.data.frames)
            })
        });
        let music = self.music.iter().map(|(name, (frames, _))| {
            let place = if name == USUAL_MUSIC { name.clone() } else { format!("tracks.{name}") };
            (format!("{place}.file"), frames)
        });
        for (place, frames) in layers.chain(music) {
            found.extend(seam(&place, frames));
            found.extend(cut_off(&place, frames));
        }
        found
    }
}

/// A part of what a game sounds like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part<'a> {
    /// The music.
    Music,
    /// The events of a kind.
    Event(&'a str),
    /// Everything that lasts.
    Loops,
}

fn height(frame: &Frame) -> f32 {
    frame.left.abs().max(frame.right.abs())
}

fn top(frames: &[Frame]) -> f32 {
    frames.iter().map(height).fold(0.0, f32::max)
}

/// Silence before a sound, which the player takes for a slow game.
fn late(place: &str, frames: &[Frame]) -> Option<Diagnostic> {
    let least = top(frames) * 0.01;
    let first = frames.iter().position(|frame| height(frame) > least)?;
    let milliseconds = first as f32 * 1_000.0 / SOUND_RATE as f32;
    (milliseconds > 5.0).then(|| {
        Diagnostic::new(
            "leading_silence",
            place,
            format!("nothing is heard in its first {milliseconds:.0} ms, so it always comes late"),
            "Cut that silence from the start of the file.",
        )
    })
}

/// An end in the middle of the wave.
fn abrupt(place: &str, frames: &[Frame]) -> Option<Diagnostic> {
    let last = frames.last().map(height)?;
    let part = last / top(frames).max(1e-9);
    (part > 0.03 && last > 0.003).then(|| {
        Diagnostic::new(
            "abrupt_end",
            place,
            format!("it stops at {:.0}% of its strength, which clicks", part * 100.0),
            "Let its last 5 ms fade to nothing.",
        )
    })
}

/// A jump from the end of what repeats to its start, larger than any other near it.
fn seam(place: &str, frames: &[Frame]) -> Option<Diagnostic> {
    const NEAR: usize = 480;
    let jump = |one: &Frame, two: &Frame| height(&(*two - *one));
    let (first, last) = (frames.first()?, frames.last()?);
    let near = frames[..frames.len().min(NEAR)].windows(2);
    let near = near.chain(frames[frames.len().saturating_sub(NEAR)..].windows(2));
    let usual = near.map(|two| jump(&two[0], &two[1])).fold(0.0, f32::max);
    let seam = jump(last, first);
    (seam > 2.0 * usual && seam > 0.003).then(|| {
        Diagnostic::new(
            "loop_discontinuity",
            place,
            "its end does not go on into its start, so it clicks each time it repeats",
            "Cut it where the wave is the same, or mix its last 20 ms into its first.",
        )
    })
}

/// Tops of the wave that are flat because they did not fit.
fn cut_off(place: &str, frames: &[Frame]) -> Option<Diagnostic> {
    let highest = top(frames);
    let is_flat = |three: &&[Frame]| {
        let flat = |side: fn(&Frame) -> f32| {
            let first = side(&three[0]);
            first.abs() >= highest * 0.999 && three.iter().all(|frame| side(frame) == first)
        };
        flat(|frame| frame.left) || flat(|frame| frame.right)
    };
    let times = frames.windows(4).filter(is_flat).count();
    (highest > 0.5 && times > 10).then(|| {
        Diagnostic::new(
            "clipping",
            place,
            format!("the tops of its wave are flat {times} times, which sounds rough"),
            "Make it again with less volume: what was cut off is lost.",
        )
    })
}

/// Which kinds of event nobody notices, from what each part adds and when each kind happened.
pub fn masked_events<'a>(
    parts: &'a BTreeMap<String, BandLevels>,
    rest: &[(&'a str, &'a BandLevels)],
    starts: &'a BTreeMap<String, Vec<usize>>,
) -> Vec<MaskedEvent> {
    let found = starts.iter().filter_map(|(kind, starts)| {
        let own = parts.get(kind)?;
        let others = parts.iter().filter(|(other, _)| *other != kind);
        let others = others.map(|(name, bands)| (name.as_str(), bands)).chain(rest.iter().copied());
        let (names, others): (Vec<&str>, Vec<&BandLevels>) = others.unzip();
        let margins = starts.iter().map(|start| (*start, own.margin(&others, *start)));
        let lost = margins.filter(|(_, margin)| BandLevels::is_masked(*margin));
        let lost: Vec<(usize, Option<f32>)> = lost.collect();
        let (first, _) = *lost.first()?;
        let alone = |index: &usize| own.margin(&[others[*index]], first).unwrap_or(0.0);
        let by = (0..names.len()).min_by(|one, two| alone(one).total_cmp(&alone(two)));
        let by = by.map(|index| names[index].to_string());
        let margins = lost.iter().filter_map(|(_, margin)| *margin);
        let worst = margins.min_by(f32::total_cmp);
        let needed_boost_db = worst.map(|worst| (COVERED_DB - worst).max(1.0) + 3.0);
        Some(MaskedEvent {
            kind: kind.clone(),
            times: lost.len(),
            total: starts.len(),
            first,
            masked_by: by,
            needed_boost_db,
        })
    });
    found.collect()
}

/// A kind of event that is not noticed every time.
#[derive(Clone, Debug, PartialEq)]
pub struct MaskedEvent {
    /// The kind.
    pub kind: String,
    /// How many times it is lost, and how many times it happened.
    pub times: usize,
    /// How many times it happened.
    pub total: usize,
    /// The frame of the mix where it is lost for the first time.
    pub first: usize,
    /// What covers it most then: another kind, or a name of the rest.
    pub masked_by: Option<String>,
    /// Decibels it needs to be noticed also the worst time; nothing when it makes almost no sound.
    pub needed_boost_db: Option<f32>,
}

#[cfg(test)]
#[path = "analysis_tests.rs"]
mod tests;
