//! What is about to be heard. Every recording is whole in memory, so the mix can know its next
//! milliseconds without making anybody wait: a sound is made that much before it is heard, from its
//! very first sample, and says here what comes.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::{Arc, Mutex};

use kira::Frame;
use kira::info::Info;
use kira::sound::Sound;

/// How far the mix knows what comes, in samples: 3 ms.
pub(crate) const AHEAD: usize = 144;
/// Most samples that Kira asks for at once.
pub(crate) const BLOCK: usize = 128;
/// Room for what comes, a power of two.
const LENGTH: usize = 512;

/// The sum of what every sound will be, before anything makes it quieter.
#[derive(Clone)]
pub(crate) struct Coming(Arc<Mutex<Sum>>);

struct Sum {
    frames: [Frame; LENGTH],
    now: usize,
}

impl Coming {
    pub(crate) fn new() -> Self {
        let sum = Mutex::new(Sum { frames: [Frame::ZERO; LENGTH], now: 0 });
        // macOS asks for the memory of a lock the first time it is taken, which the thread of the sound
        // must never do.
        drop(sum.lock());
        Self(Arc::new(sum))
    }

    /// Says that `frames` will be heard from `samples` after the start of this block. Only the thread
    /// of the sound comes here, so it never waits.
    pub(crate) fn add(&self, samples: usize, frames: impl IntoIterator<Item = Frame>) {
        if let Ok(mut sum) = self.0.try_lock() {
            let start = sum.now + samples;
            for (index, frame) in frames.into_iter().take(LENGTH - samples).enumerate() {
                sum.frames[(start + index) % LENGTH] += frame;
            }
        }
    }

    /// Gives `out` the frames that come from `samples` after the start of this block.
    pub(crate) fn read(&self, samples: usize, out: &mut [Frame]) {
        if let Ok(sum) = self.0.try_lock() {
            for (index, frame) in out.iter_mut().enumerate() {
                *frame = sum.frames[(sum.now + samples + index) % LENGTH];
            }
        }
    }

    /// Goes to the next block, after one of `samples`.
    pub(crate) fn pass(&self, samples: usize) {
        if let Ok(mut sum) = self.0.try_lock() {
            for index in 0..samples {
                let place = (sum.now + index) % LENGTH;
                sum.frames[place] = Frame::ZERO;
            }
            sum.now = (sum.now + samples) % LENGTH;
        }
    }
}

/// A sound that is made [`AHEAD`] samples before it is heard. It starts as soon as without this.
pub(crate) struct Early {
    sound: Box<dyn Sound>,
    coming: Coming,
    /// The strength of its group.
    volume: f32,
    frames: [Frame; LENGTH],
    made: usize,
    heard: usize,
    /// Where it ends, once that is known.
    end: Option<usize>,
}

impl Early {
    pub(crate) fn new(sound: Box<dyn Sound>, coming: &Coming, volume: f32) -> Self {
        let frames = [Frame::ZERO; LENGTH];
        Self { sound, coming: coming.clone(), volume, frames, made: 0, heard: 0, end: None }
    }

    fn make(&mut self, mut samples: usize, seconds: f64, info: &Info) {
        while samples > 0 {
            let part = samples.min(BLOCK);
            let mut frames = [Frame::ZERO; BLOCK];
            if self.end.is_none() {
                self.sound.process(&mut frames[..part], seconds, info);
                let volume = self.volume;
                self.coming
                    .add(self.made - self.heard, frames[..part].iter().map(|it| *it * volume));
            }
            for (index, frame) in frames[..part].iter().enumerate() {
                self.frames[(self.made + index) % LENGTH] = *frame;
            }
            self.made += part;
            samples -= part;
            if self.end.is_none() && self.sound.finished() {
                self.end = Some(self.made);
            }
        }
    }
}

impl Sound for Early {
    fn on_start_processing(&mut self) {
        self.sound.on_start_processing();
    }

    fn process(&mut self, frames: &mut [Frame], seconds: f64, info: &Info) {
        for part in frames.chunks_mut(BLOCK) {
            self.make((self.heard + part.len() + AHEAD) - self.made, seconds, info);
            for (index, frame) in part.iter_mut().enumerate() {
                *frame = self.frames[(self.heard + index) % LENGTH];
            }
            self.heard += part.len();
        }
    }

    fn finished(&self) -> bool {
        self.end.is_some_and(|end| self.heard >= end)
    }
}
