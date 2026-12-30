//! From which side a sound comes, for headphones: the ear that is farther hears it later and duller,
//! by the round head of Brown and Duda (1998, "A structural model for binaural sound synthesis").
//! With speakers both ears hear both sides, so this would only harm the sound there.
//!
//! It only adds, multiplies, divides and takes square roots, which give the same bits on every system.
#![deny(clippy::disallowed_methods)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::f32::consts::FRAC_PI_2;

use forja_schema::SOUND_RATE;
use kira::command::{CommandReader, CommandWriter, command_writer_and_reader};
use kira::info::Info;
use kira::sound::static_sound::{StaticSoundData, StaticSoundHandle};
use kira::sound::{Sound, SoundData};
use kira::{Frame, Panning, Tween};

use crate::ahead::{Coming, Early};
use crate::place::WIDEST_PAN;

/// Seconds that sound takes to go over half the width of a head of 17.5 centimetres.
const HEAD_SECONDS: f32 = 0.0875 / 343.0;
/// Where the head starts to cover high tones, in radians per second, and twice the rate of the mix.
const COVERED_FROM: f32 = 2.0 / HEAD_SECONDS;
const TWICE_RATE: f32 = 2.0 * SOUND_RATE as f32;
/// How strong high tones from the front are for each ear in that model, as a share of the low ones. The
/// recording is taken as heard from there, so that such a sound does not change.
const HIGH_IN_FRONT: f32 = 1.05 - 0.95 * 0.309_017;
/// Samples that an ear remembers; the farther one is 32 behind at most. It is a power of two.
const MEMORY: usize = 64;
/// The part of a change of side that is done in each sample: most of it is done in 10 ms.
const GLIDE: f32 = 0.002;

/// A sound that is playing, and the side that it comes from.
pub(crate) struct Playing {
    pub sound: StaticSoundHandle,
    side: Option<CommandWriter<f32>>,
}

impl Playing {
    /// `pan` is the one of speakers.
    pub(crate) fn move_to(&mut self, pan: f32, change: Tween) {
        match &mut self.side {
            Some(side) => side.write(pan / WIDEST_PAN),
            None => self.sound.set_panning(pan, change),
        }
    }
}

/// A sound that is about to start.
pub(crate) struct Placed {
    pub data: StaticSoundData,
    /// The one of speakers.
    pub pan: f32,
    pub for_headphones: bool,
    pub coming: Coming,
    /// The strength of its group.
    pub volume: f32,
}

impl SoundData for Placed {
    type Error = ();
    type Handle = Playing;

    fn into_sound(self) -> Result<(Box<dyn Sound>, Playing), ()> {
        if !self.for_headphones {
            let (sound, handle) = self.data.panning(self.pan).into_sound()?;
            let early = Early::new(sound, &self.coming, self.volume);
            return Ok((Box::new(early), Playing { sound: handle, side: None }));
        }
        let (sound, handle) = self.data.panning(Panning::CENTER).into_sound()?;
        let (writer, reader) = command_writer_and_reader();
        let side = self.pan / WIDEST_PAN;
        let ears = [-1.0, 1.0].map(|at| Ear::new(at, side));
        let head = Head { sound, ears, side, wanted: side, reader, ending: 0 };
        let early = Early::new(Box::new(head), &self.coming, self.volume);
        Ok((Box::new(early), Playing { sound: handle, side: Some(writer) }))
    }
}

struct Head {
    sound: Box<dyn Sound>,
    ears: [Ear; 2],
    /// -1 is all left, 1 is all right.
    side: f32,
    wanted: f32,
    reader: CommandReader<f32>,
    /// Samples since the sound ended, which the farther ear still hears for a moment.
    ending: usize,
}

impl Sound for Head {
    fn on_start_processing(&mut self) {
        self.sound.on_start_processing();
        if let Some(wanted) = self.reader.read() {
            self.wanted = wanted;
        }
    }

    fn process(&mut self, frames: &mut [Frame], seconds: f64, info: &Info) {
        if self.sound.finished() {
            frames.fill(Frame::ZERO);
            self.ending += frames.len();
        } else {
            self.sound.process(frames, seconds, info);
        }
        for part in frames.chunks_mut(16) {
            for _ in 0..part.len() {
                self.side += (self.wanted - self.side) * GLIDE;
            }
            let [left, right] = &mut self.ears;
            left.turn(self.side, part.len());
            right.turn(self.side, part.len());
            for frame in part {
                *frame = Frame::new(left.hear(frame.left), right.hear(frame.right));
            }
        }
    }

    fn finished(&self) -> bool {
        self.sound.finished() && self.ending >= MEMORY
    }
}

/// How an ear hears a sound from one side.
#[derive(Clone, Copy)]
struct Hearing {
    /// In samples.
    delay: f32,
    /// How much stronger high tones are than from the front. Low ones go around the head.
    clearer: f32,
}

impl Hearing {
    /// `towards` goes from 1, a sound right at the ear, to -1, one at the other.
    fn of(towards: f32) -> Self {
        let around = -towards.min(0.0);
        let seconds = HEAD_SECONDS * (around + arc_sine(around));
        // Darkest at 150 degrees from the ear, and a little clearer right behind the head.
        let angle = FRAC_PI_2 - arc_sine(towards.abs()) * towards.signum();
        let high = |angle: f32| 1.05 + 0.95 * cosine(angle * 1.2);
        Self { delay: seconds * SOUND_RATE as f32, clearer: high(angle) - high(FRAC_PI_2) }
    }
}

struct Ear {
    /// -1 is the left one and 1 the right one.
    at: f32,
    now: Hearing,
    /// What is added in each sample.
    step: Hearing,
    past: [f32; MEMORY],
    index: usize,
    last_in: f32,
    last_out: f32,
}

impl Ear {
    fn new(at: f32, side: f32) -> Self {
        let step = Hearing { delay: 0.0, clearer: 0.0 };
        let now = Hearing::of(at * side);
        Self { at, now, step, past: [0.0; MEMORY], index: 0, last_in: 0.0, last_out: 0.0 }
    }

    fn turn(&mut self, side: f32, samples: usize) {
        let wanted = Hearing::of(self.at * side);
        let share = 1.0 / samples as f32;
        self.step.delay = (wanted.delay - self.now.delay) * share;
        self.step.clearer = (wanted.clearer - self.now.clearer) * share;
    }

    /// A shelf filter that leaves a sound from the front as it is, bit by bit.
    fn hear(&mut self, sample: f32) -> f32 {
        self.now.delay += self.step.delay;
        self.now.clearer += self.step.clearer;
        self.past[self.index % MEMORY] = sample;
        let whole = self.now.delay as usize;
        let read = |back: usize| self.past[(self.index + MEMORY - back) % MEMORY];
        let (near, far) = (read(whole), read(whole + 1));
        let delayed = near + (far - near) * (self.now.delay - whole as f32);
        self.index = (self.index + 1) % MEMORY;

        let scale = 1.0 / (HIGH_IN_FRONT * TWICE_RATE + COVERED_FROM);
        let kept = (COVERED_FROM - HIGH_IN_FRONT * TWICE_RATE) * scale;
        let heard = delayed
            + kept * (self.last_in - self.last_out)
            + self.now.clearer * TWICE_RATE * scale * (delayed - self.last_in);
        self.last_in = delayed;
        self.last_out = if heard.abs() < 1e-15 { 0.0 } else { heard };
        self.last_out
    }
}

/// Within 0.0002 for 0 to 1, and exact at 0.
fn arc_sine(x: f32) -> f32 {
    let bend = FRAC_PI_2 + x * (-0.212_114_4 + x * (0.074_261 - x * 0.018_729_3));
    FRAC_PI_2 - f32::sqrt(1.0 - x) * bend
}

/// Within 0.0002 for 0 to 1.2 half turns, by the first terms of the sine of half the angle.
fn cosine(angle: f32) -> f32 {
    let half = angle / 2.0;
    let square = half * half;
    let terms = 1.0 / 6.0 - square * (1.0 / 120.0 - square * (1.0 / 5_040.0 - square / 362_880.0));
    let sine = half * (1.0 - square * terms);
    1.0 - 2.0 * sine * sine
}

#[cfg(test)]
#[path = "head_tests.rs"]
mod tests;
