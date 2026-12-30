//! A recording that repeats and changes its height without losing quality: between two samples it
//! reads the wave that a converter would make, with a windowed sinc of 32 samples.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::Arc;

use kira::command::{CommandReader, CommandWriter, command_writer_and_reader};
use kira::info::Info;
use kira::sound::Sound;
use kira::{Frame, Panning};

use crate::ahead::{AHEAD, Coming};
use crate::path_filter::{PathFilter, PathLoss};
use crate::voice::Bus;

const TAPS: usize = 32;
/// Places between two samples that the table has; those between them are mixed.
const PLACES: usize = 128;
/// Tables for each octave of speed above 1, and all: up to three octaves.
const PER_OCTAVE: usize = 4;
const TABLES: usize = 3 * PER_OCTAVE + 1;
/// How much of the band is kept, and how fast the window falls.
const KEPT: f64 = 0.93;
const KAISER: f64 = 8.0;

type Weights = [f32; TAPS];

/// The weights to read between samples. A faster sound needs its highest tones taken away, or they
/// would come back as others that are not in it.
pub(crate) struct SincTable(Vec<[Weights; PLACES + 1]>);

impl SincTable {
    /// For a game without loops.
    pub(crate) fn none() -> Self {
        Self(Vec::new())
    }

    pub(crate) fn new() -> Self {
        let table = |index: usize| {
            let kept = KEPT / 2.0_f64.powf(index as f64 / PER_OCTAVE as f64);
            std::array::from_fn(|place| weights(kept, place as f64 / PLACES as f64))
        };
        Self((0..TABLES).map(table).collect())
    }

    /// The frame `part` after `whole`, with all the tones.
    pub(crate) fn exact(&self, frames: &[Frame], whole: usize, part: f32) -> Frame {
        self.read(frames, whole, part, 0)
    }

    /// The recording at `whole` and a part between 0 and 1 more.
    fn read(&self, frames: &[Frame], whole: usize, part: f32, table: usize) -> Frame {
        let place = part * PLACES as f32;
        let index = (place as usize).min(PLACES - 1);
        let between = place - index as f32;
        let (low, high) = (&self.0[table][index], &self.0[table][index + 1]);
        let first = whole + frames.len() * TAPS - (TAPS / 2 - 1);
        let first = first % frames.len();
        let mut near = [Frame::ZERO; TAPS];
        let near: &[Frame; TAPS] = match frames.get(first..).and_then(|it| it.first_chunk()) {
            Some(near) => near,
            None => {
                for (index, frame) in near.iter_mut().enumerate() {
                    *frame = frames[(first + index) % frames.len()];
                }
                &near
            }
        };
        // Four sums side by side, which a processor does at once.
        let (mut left, mut right) = ([0.0_f32; 4], [0.0_f32; 4]);
        let fours = near.as_chunks::<4>().0.iter();
        let weights = low.as_chunks::<4>().0.iter().zip(high.as_chunks::<4>().0);
        for (near, (low, high)) in fours.zip(weights) {
            let weight: [f32; 4] =
                std::array::from_fn(|lane| low[lane] + (high[lane] - low[lane]) * between);
            for lane in 0..4 {
                left[lane] += near[lane].left * weight[lane];
                right[lane] += near[lane].right * weight[lane];
            }
        }
        Frame::new(left.iter().sum(), right.iter().sum())
    }
}

fn weights(kept: f64, part: f64) -> Weights {
    let raw: [f64; TAPS] = std::array::from_fn(|tap| {
        let away = tap as f64 - (TAPS / 2 - 1) as f64 - part;
        let angle = std::f64::consts::PI * kept * away;
        let sinc = if angle == 0.0 { 1.0 } else { angle.sin() / angle };
        let edge = 1.0 - (away / (TAPS / 2) as f64).powi(2);
        sinc * bessel(KAISER * edge.max(0.0).sqrt())
    });
    // Without this the volume would change a little with the place.
    let sum: f64 = raw.iter().sum();
    raw.map(|weight| (weight / sum) as f32)
}

/// The first modified Bessel function of order 0, by its series.
fn bessel(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for index in 1..30 {
        term *= (x / 2.0 / f64::from(index)).powi(2);
        sum += term;
    }
    sum
}

/// How it sounds from now on.
#[derive(Clone, Copy)]
pub(crate) struct LoopParams {
    pub strength: f32,
    pub pan: f32,
    pub speed: f32,
    pub way: PathLoss,
    /// Samples until it is so.
    pub change: f32,
    /// Whether it is over then.
    pub is_last: bool,
}

pub(crate) struct LoopVoice {
    frames: Arc<[Frame]>,
    between: Arc<SincTable>,
    whole: usize,
    part: f32,
    sides: Frame,
    speed: f32,
    /// Added in each sample, while `left` is above 0.
    step: (Frame, f32),
    left: usize,
    wanted: LoopParams,
    filter: PathFilter,
    reader: CommandReader<LoopParams>,
    coming: Coming,
    volume: f32,
    has_begun: bool,
}

impl LoopVoice {
    /// Starts at the frame `start` from silence. In headphones the side is made by the head.
    pub(crate) fn new(
        frames: Arc<[Frame]>,
        start: usize,
        tone: LoopParams,
        between: &Arc<SincTable>,
        group: &Bus,
    ) -> (Self, CommandWriter<LoopParams>) {
        let (writer, reader) = command_writer_and_reader();
        let mut lasting = Self {
            frames,
            between: Arc::clone(between),
            whole: start,
            part: 0.0,
            sides: Frame::ZERO,
            speed: tone.speed,
            step: (Frame::ZERO, 0.0),
            left: 0,
            wanted: tone,
            filter: PathFilter::new(tone.way),
            reader,
            coming: group.coming.clone(),
            volume: group.volume,
            has_begun: false,
        };
        lasting.change(tone);
        (lasting, writer)
    }

    fn change(&mut self, tone: LoopParams) {
        let share = 1.0 / tone.change.max(1.0);
        let sides = Frame::from_mono(tone.strength).panned(Panning(tone.pan));
        self.step = ((sides - self.sides) * share, (tone.speed - self.speed) * share);
        self.left = tone.change.max(1.0) as usize;
        self.filter.wanted = tone.way;
        self.wanted = tone;
    }

    fn next(&mut self) -> Frame {
        if self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.sides =
                    Frame::from_mono(self.wanted.strength).panned(Panning(self.wanted.pan));
                self.speed = self.wanted.speed;
            } else {
                self.sides += self.step.0;
                self.speed += self.step.1;
            }
        }
        let is_exact = self.speed == 1.0 && self.part == 0.0;
        let frame = if is_exact {
            self.frames[self.whole]
        } else {
            let table = (self.speed.max(1.0).log2() * PER_OCTAVE as f32).ceil() as usize;
            self.between.read(&self.frames, self.whole, self.part, table.min(TABLES - 1))
        };
        self.part += self.speed;
        let whole = self.part as usize;
        self.part -= whole as f32;
        self.whole = (self.whole + whole) % self.frames.len();
        Frame::new(frame.left * self.sides.left, frame.right * self.sides.right)
    }

    /// Says what comes, as if nothing changed until then. A sample beside the right one is near enough.
    fn say_what_comes(&self, samples: usize) {
        let from = if self.has_begun { AHEAD } else { samples };
        let sides = self.sides * self.volume;
        let frames = (from - samples..AHEAD).map(|index| {
            let place = self.whole + (self.part + index as f32 * self.speed) as usize;
            let frame = self.frames[place % self.frames.len()];
            Frame::new(frame.left * sides.left, frame.right * sides.right)
        });
        self.coming.add(from, frames);
    }
}

impl Sound for LoopVoice {
    fn on_start_processing(&mut self) {
        if let Some(tone) = self.reader.read() {
            self.change(tone);
        }
    }

    fn process(&mut self, frames: &mut [Frame], _: f64, _: &Info) {
        for frame in frames.iter_mut() {
            *frame = if self.finished() { Frame::ZERO } else { self.next() };
        }
        self.filter.hear(frames);
        self.say_what_comes(frames.len());
        self.has_begun = true;
    }

    fn finished(&self) -> bool {
        self.wanted.is_last && self.left == 0
    }
}
