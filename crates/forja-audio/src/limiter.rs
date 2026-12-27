use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use kira::Frame;
use kira::effect::Effect;
use kira::info::Info;

/// -1 decibel: leaves room for the peaks that a converter makes between two samples.
const CEILING: f32 = 0.891_250_9;
const RECOVERY_SECONDS: f64 = 0.1;

/// Lowers the whole mix while it is too loud, so that many sounds at once never clip. It answers
/// within the same sample: looking ahead would sound a little smoother and delay every sound.
pub(crate) struct Limiter {
    gain: f32,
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

impl Limiter {
    pub(crate) fn new() -> (Self, Arc<LowestGain>) {
        let lowest = Arc::new(LowestGain(AtomicU32::new(1.0_f32.to_bits())));
        (Self { gain: 1.0, lowest: Arc::clone(&lowest) }, lowest)
    }

    fn limit(&mut self, frames: &mut [Frame], recovery: f32) {
        let mut lowest = 1.0_f32;
        for frame in frames {
            let peak = frame.left.abs().max(frame.right.abs());
            self.gain = (self.gain + (1.0 - self.gain) * recovery).min(CEILING / peak);
            lowest = lowest.min(self.gain);
            *frame = Frame::new(frame.left * self.gain, frame.right * self.gain);
        }
        // Positive numbers have the order of their bits.
        self.lowest.0.fetch_min(lowest.to_bits(), Ordering::Relaxed);
    }
}

impl Effect for Limiter {
    fn process(&mut self, frames: &mut [Frame], seconds_per_frame: f64, _: &Info) {
        self.limit(frames, (seconds_per_frame / RECOVERY_SECONDS).min(1.0) as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_a_normal_mix_alone_and_never_passes_the_ceiling() {
        let (mut limiter, lowest) = Limiter::new();
        let quiet: Vec<Frame> = (0..100).map(|i| Frame::new(i as f32 * 0.008, -0.5)).collect();
        let mut frames = quiet.clone();
        limiter.limit(&mut frames, 0.001);
        assert_eq!(frames, quiet);
        assert_eq!(lowest.decibels(), 0.0);

        let mut loud = vec![Frame::new(0.1, -8.0); 10];
        limiter.limit(&mut loud, 0.001);
        assert!(loud.iter().all(|frame| frame.right.abs() <= CEILING + 1e-6));
        assert!((lowest.decibels() + 19.06).abs() < 0.01);

        let mut after = vec![Frame::from_mono(0.5); 20_000];
        limiter.limit(&mut after, 0.001);
        assert!(after[0].left < 0.1, "it recovers without a jump");
        assert!((after[19_999].left - 0.5).abs() < 1e-3);
    }
}
