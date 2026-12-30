#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use kira::Frame;
use kira::effect::Effect;
use kira::info::Info;

use crate::ahead::{AHEAD, BLOCK, Coming};

/// -1 decibel, also between two samples, where a converter makes the wave.
const CEILING: f32 = 0.891_250_9;
/// Longer than from one crest to the next of the lowest tones, or the gain would follow the wave.
const HOLD_SECONDS: f64 = 0.02;
const RECOVERY_SECONDS: f64 = 0.15;
/// Samples from knowing of a peak to hearing it. The two next to it are needed too.
const WAY: usize = AHEAD - 3;
/// A whole number that means a gain of 1: sums of whole numbers never drift.
const ONE: f32 = 1_073_741_824.0;
/// The least that the gain recovers in each sample, so that the mix is again as it was recorded.
const SLOWEST: f32 = 1e-7;

/// Lowers the whole mix while it is too loud, so that many sounds at once never clip. It knows what
/// comes, so it is already low when a peak arrives and nobody hears it change.
pub(crate) struct Limiter {
    coming: Coming,
    /// The gain that the loudest peak of the last moments needs, and for how many samples it stays.
    held: f32,
    stays: u32,
    /// The gains of the last [`WAY`] samples, whose mean is heard: a straight way to each one.
    gains: [i64; WAY],
    sum: i64,
    index: usize,
    lowest: Arc<LowestGain>,
}

/// The most the limiter has lowered the mix.
pub(crate) struct LowestGain(AtomicU32);

impl LowestGain {
    /// Decibels taken away at the worst moment; 0 when the mix was never too loud.
    pub(crate) fn decibels(&self) -> f32 {
        20.0 * f32::from_bits(self.0.load(Ordering::Relaxed)).log10()
    }
}

/// How it changes in each sample.
#[derive(Clone, Copy)]
struct Pace {
    hold: u32,
    recovery: f32,
}

impl Limiter {
    pub(crate) fn new(coming: Coming) -> (Self, Arc<LowestGain>) {
        let lowest = Arc::new(LowestGain(AtomicU32::new(1.0_f32.to_bits())));
        let mut limiter = Self {
            coming,
            held: 1.0,
            stays: 0,
            gains: [0; WAY],
            sum: 0,
            index: 0,
            lowest: Arc::clone(&lowest),
        };
        limiter.stay_at(1.0);
        (limiter, lowest)
    }

    fn limit(&mut self, frames: &mut [Frame], pace: Pace) {
        // The two before and the three after are for the wave between samples.
        let mut coming = [Frame::ZERO; BLOCK + 6];
        self.coming.read(WAY - 2, &mut coming[..frames.len() + 6]);
        self.coming.pass(frames.len());
        let mut lowest = 1.0_f32;
        for (index, frame) in frames.iter_mut().enumerate() {
            let gain = self.next(crest(&coming[index..index + 6]), pace);
            let peak = frame.left.abs().max(frame.right.abs());
            let gain = if peak * gain > CEILING {
                // An echo, or a sound that begins at its loudest: nothing said that it was coming.
                self.stay_at(CEILING / peak);
                self.stays = pace.hold;
                self.held
            } else {
                gain
            };
            lowest = lowest.min(gain);
            *frame = Frame::new(frame.left * gain, frame.right * gain);
        }
        // Positive numbers have the order of their bits.
        self.lowest.0.fetch_min(lowest.to_bits(), Ordering::Relaxed);
    }

    /// The gain now, when `peak` is heard [`WAY`] samples later.
    fn next(&mut self, peak: f32, pace: Pace) -> f32 {
        let needed = if peak > CEILING { CEILING / peak } else { 1.0 };
        if needed <= self.held {
            (self.held, self.stays) = (needed, pace.hold);
        } else if self.stays > 0 {
            self.stays -= 1;
        } else {
            // Never smaller than what a number of 32 bits this near to 1 can grow.
            let next = self.held + ((1.0 - self.held) * pace.recovery).max(SLOWEST);
            self.held = next.min(needed);
        }
        let whole = (self.held * ONE) as i64;
        self.sum += whole - self.gains[self.index];
        self.gains[self.index] = whole;
        self.index = (self.index + 1) % WAY;
        (self.sum / WAY as i64) as f32 / ONE
    }

    fn stay_at(&mut self, gain: f32) {
        self.held = gain;
        self.gains = [(gain * ONE) as i64; WAY];
        self.sum = self.gains.iter().sum();
    }
}

/// The highest point at the third of six frames and in the middle between it and the next.
fn crest(frames: &[Frame]) -> f32 {
    let [a, b, c, d, e, f] = frames else { return 0.0 };
    let middle = (*c + *d) * 0.585_937_5 - (*b + *e) * 0.097_656_25 + (*a + *f) * 0.011_718_75;
    let highest = |frame: Frame| frame.left.abs().max(frame.right.abs());
    highest(*c).max(highest(middle))
}

impl Effect for Limiter {
    fn process(&mut self, frames: &mut [Frame], seconds_per_frame: f64, _: &Info) {
        let pace = Pace {
            hold: (HOLD_SECONDS / seconds_per_frame) as u32,
            recovery: (seconds_per_frame / RECOVERY_SECONDS).min(1.0) as f32,
        };
        frames.chunks_mut(BLOCK).for_each(|part| self.limit(part, pace));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACE: Pace = Pace { hold: 960, recovery: 0.000_14 };

    /// What is heard of `frames`, known before they come or not.
    fn heard(frames: &[Frame], is_known: bool) -> (Vec<Frame>, f32) {
        let coming = Coming::new();
        let (mut limiter, lowest) = Limiter::new(coming.clone());
        let mut heard = frames.to_vec();
        if is_known {
            coming.add(0, frames[..AHEAD].iter().copied());
        }
        for (index, part) in heard.chunks_mut(BLOCK).enumerate() {
            if is_known {
                let known = frames.iter().skip(index * BLOCK + AHEAD).take(BLOCK);
                coming.add(AHEAD, known.copied());
            }
            limiter.limit(part, PACE);
        }
        (heard, lowest.decibels())
    }

    #[test]
    fn leaves_a_normal_mix_alone_and_never_passes_the_ceiling() {
        let quiet: Vec<Frame> = (0..500).map(|i| Frame::new(i as f32 * 0.001, -0.5)).collect();
        for is_known in [false, true] {
            assert_eq!(heard(&quiet, is_known), (quiet.clone(), 0.0));
            let mut loud = quiet.clone();
            loud[300..400].fill(Frame::new(0.1, -8.0));
            loud.resize(100_000, Frame::from_mono(0.5));
            let (heard, lowest) = heard(&loud, is_known);
            assert!(heard.iter().all(|frame| frame.right.abs() <= CEILING + 1e-6));
            assert!((-20.7..-19.0).contains(&lowest), "{lowest}");
            assert!(heard[500].left < 0.1, "it recovers without a jump");
            assert_eq!(heard[99_999].left, 0.5, "and is again as recorded");
        }
    }

    #[test]
    fn what_is_known_to_come_is_lowered_little_by_little() {
        let mut frames = vec![Frame::from_mono(0.8); 1_024];
        frames[512..].fill(Frame::from_mono(3.2));
        let (heard, _) = heard(&frames, true);
        let steps = heard[..512].windows(2).map(|pair| (pair[1].left - pair[0].left).abs());
        assert!(steps.fold(0.0, f32::max) < 0.02);
        assert!((0.75..=CEILING).contains(&heard[512].left));
    }
}
