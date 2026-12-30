//! What the way to the player takes from a sound: air takes the highest tones of what is far, and
//! something solid in between leaves little more than the low ones.
#![allow(clippy::arithmetic_side_effects)]

use kira::Frame;

/// Decibels that a metre of air takes at 8 kHz: ISO 9613-1 at 20 degrees and half of the moisture.
/// Half that frequency loses about a quarter of it.
const AIR_DB: f32 = 0.077;
/// The part of a change that is heard through a wall in each sample: 6 decibels less at 500 per second
/// and 12 more for each octave above.
const WALL: f32 = 0.063;
/// The strength of the low tones that go through or around it.
const THROUGH: f32 = 0.6;
/// The part of a change of place that is done in each sample: most of it is done in 20 ms.
const GLIDE: f32 = 0.001;

/// Which losses a game asks for.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PathModel {
    pub occlusion: bool,
    pub air_absorption: bool,
}

/// How much is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PathLoss {
    /// The part of the last sample that is left in each one, in both filters of the air.
    air: f32,
    /// How much of the sound comes straight, from 0 to 1.
    open: f32,
}

impl PathLoss {
    pub(crate) const CLEAR: Self = Self { air: 0.0, open: 1.0 };

    /// `occlusion` is the share that something solid covers, from 0 to 1.
    pub(crate) fn new(metres: f32, occlusion: f32) -> Self {
        // Two equal filters share the loss. The answer of each at a sixth of the rate, solved for it.
        let kept = 10.0_f32.powf(
            -AIR_DB * if metres.is_finite() { metres.clamp(0.0, 1_000.0) } else { 0.0 } / 20.0,
        );
        let (lost, sum) = (1.0 - kept, 2.0 - kept);
        let air = if lost > 1e-3 {
            (sum - (sum * sum - 4.0 * lost * lost).max(0.0).sqrt()) / (2.0 * lost)
        } else {
            0.0
        };
        let open = 1.0 - occlusion.clamp(0.0, 1.0);
        Self { air, open: if open.is_finite() { open } else { 1.0 } }
    }
}

/// The filter of one sound.
pub(crate) struct PathFilter {
    now: PathLoss,
    pub wanted: PathLoss,
    air: [Frame; 2],
    wall: [Frame; 2],
}

impl PathFilter {
    pub(crate) fn new(way: PathLoss) -> Self {
        Self { now: way, wanted: way, air: [Frame::ZERO; 2], wall: [Frame::ZERO; 2] }
    }

    /// Leaves a clear sound as it is, bit by bit.
    pub(crate) fn hear(&mut self, frames: &mut [Frame]) {
        if self.now == PathLoss::CLEAR && self.wanted == PathLoss::CLEAR {
            return;
        }
        for frame in frames {
            self.now.air += (self.wanted.air - self.now.air) * GLIDE;
            self.now.open += (self.wanted.open - self.now.open) * GLIDE;
            for kept in &mut self.air {
                *kept = *frame + (*kept - *frame) * self.now.air;
                *frame = *kept;
            }
            let mut low = *frame;
            for kept in &mut self.wall {
                *kept += (low - *kept) * WALL;
                low = *kept;
            }
            *frame = *frame * self.now.open + low * ((1.0 - self.now.open) * THROUGH);
        }
        for kept in self.air.iter_mut().chain(&mut self.wall) {
            // Smaller and smaller numbers would make a processor slow.
            if kept.left.abs().max(kept.right.abs()) < 1e-15 {
                *kept = Frame::ZERO;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decibels that a tone loses.
    fn lost(way: PathLoss, per_second: f32) -> f32 {
        let step = per_second * std::f32::consts::TAU / 48_000.0;
        let wave = |i: usize| (i as f32 * step).sin();
        let mut frames: Vec<Frame> = (0..9_600).map(|i| Frame::from_mono(wave(i))).collect();
        PathFilter::new(way).hear(&mut frames);
        let strength = frames[4_800..].iter().map(|it| it.left * it.left).sum::<f32>() / 2_400.0;
        -10.0 * strength.log10()
    }

    #[test]
    fn air_takes_the_high_tones_of_what_is_far() {
        assert_eq!(PathLoss::new(0.0, 0.0), PathLoss::CLEAR);
        for (metres, per_second, wanted, margin) in [
            (50.0, 8_000.0, 3.85, 0.1),
            (200.0, 8_000.0, 15.4, 0.3),
            (50.0, 500.0, 0.0, 0.1),
            (50.0, 4_000.0, 1.2, 0.3),
        ] {
            let lost = lost(PathLoss::new(metres, 0.0), per_second);
            assert!((lost - wanted).abs() < margin, "{metres} {per_second}: {lost}");
        }
    }

    #[test]
    fn a_wall_leaves_the_low_tones() {
        let behind = PathLoss::new(0.0, 1.0);
        let (low, middle, high) =
            (lost(behind, 80.0), lost(behind, 1_000.0), lost(behind, 6_000.0));
        assert!(
            low < 5.0 && (12.0..22.0).contains(&middle) && high > 35.0,
            "{low} {middle} {high}"
        );
        assert!(lost(PathLoss::new(0.0, 0.5), 6_000.0) < 7.0);
    }
}
