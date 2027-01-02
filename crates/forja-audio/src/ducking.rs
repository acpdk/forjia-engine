//! The music leaves room for the effects: only in the tones where both coincide, only as much as is
//! needed to hear the effect, and only while it lasts. The rest of the music goes on as recorded.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use forja_schema::SOUND_RATE;
use kira::Frame;
use kira::effect::Effect;
use kira::info::Info;

const BANDS: usize = 4;
/// The middle of each band, in waves per second. Each is about two octaves wide.
const CENTRES: [f32; BANDS] = [120.0, 500.0, 2_000.0, 7_000.0];
const SHARPNESS: f32 = 0.7;
/// How much louder than the music an effect should be in its band, in decibels.
const CLEARLY_HEARD_DB: f32 = 6.0;
/// An effect this much below the music is a detail that does not ask for room, and one 8 decibels
/// above that asks for all it needs.
const DETAIL_DB: f32 = -14.0;
/// Below this power nothing asks for room: 60 decibels under the loudest.
const SILENCE: f32 = 1e-6;
/// Samples between two decisions.
const STEP: usize = 16;

/// The power of the effects in each band, from the track of the effects to that of the music.
#[derive(Clone)]
struct Heard(Arc<[AtomicU32; BANDS]>);

/// A filter that leaves a band, by the state variables of Andrew Simper: steady while it changes.
#[derive(Clone, Copy)]
struct Band {
    g: f32,
    state: [Frame; 2],
}

impl Band {
    fn new(centre: f32) -> Self {
        let g = (std::f32::consts::PI * centre / SOUND_RATE as f32).tan();
        Self { g, state: [Frame::ZERO; 2] }
    }

    /// `k` is how wide the band is.
    fn next(&mut self, frame: Frame, k: f32) -> Frame {
        let [one, two] = self.state;
        let scale = 1.0 / (1.0 + self.g * (self.g + k));
        let rest = frame - two;
        let band = (one + rest * self.g) * scale;
        let low = two + band * self.g;
        self.state = [band * 2.0 - one, low * 2.0 - two];
        band
    }

    fn rest(&mut self) {
        for kept in &mut self.state {
            if kept.left.abs().max(kept.right.abs()) < 1e-15 {
                *kept = Frame::ZERO;
            }
        }
    }
}

/// Follows the power in each band.
struct Meter {
    bands: [Band; BANDS],
    power: [f32; BANDS],
    /// The part of a rise and of a fall that is followed in each [`STEP`].
    rise: f32,
    fall: f32,
}

impl Meter {
    fn new(rise_seconds: f32, fall_seconds: f32) -> Self {
        let share = |seconds: f32| STEP as f32 / SOUND_RATE as f32 / seconds;
        let (rise, fall) = (share(rise_seconds), share(fall_seconds));
        Self { bands: CENTRES.map(Band::new), power: [0.0; BANDS], rise, fall }
    }

    /// Takes in at most [`STEP`] frames.
    fn hear(&mut self, frames: &[Frame]) {
        for (band, power) in self.bands.iter_mut().zip(&mut self.power) {
            let mut sum = 0.0;
            for frame in frames {
                let part = band.next(*frame, 1.0 / SHARPNESS) * (1.0 / SHARPNESS);
                sum += part.left * part.left + part.right * part.right;
            }
            let now = sum / frames.len() as f32;
            *power += (now - *power) * if now > *power { self.rise } else { self.fall };
            if *power < 1e-20 {
                *power = 0.0;
            }
            band.rest();
        }
    }
}

/// On the track of the effects, which it does not change.
pub(crate) struct Sidechain {
    meter: Meter,
    heard: Heard,
}

/// On the track of the music.
pub(crate) struct Ducker {
    meter: Meter,
    heard: Heard,
    /// How much stronger the effects leave their track than the music leaves its own, in power.
    ratio: f32,
    /// Most that it gives, in decibels.
    most_db: f32,
    bands: [Band; BANDS],
    /// Decibels that each band gives now.
    given: [f32; BANDS],
}

/// Both ends. `effects` and `music` are the strengths of the two groups.
pub(crate) fn ducking(effects: f32, music: f32, most_db: f32) -> (Sidechain, Ducker) {
    let heard = Heard(Arc::new(std::array::from_fn(|_| AtomicU32::new(0))));
    let asks = Sidechain { meter: Meter::new(0.004, 0.15), heard: heard.clone() };
    let gives = Ducker {
        meter: Meter::new(0.1, 0.4),
        heard,
        ratio: (effects / music.max(1e-3)).powi(2),
        most_db,
        bands: CENTRES.map(Band::new),
        given: [0.0; BANDS],
    };
    (asks, gives)
}

impl Effect for Sidechain {
    fn process(&mut self, frames: &mut [Frame], _: f64, _: &Info) {
        for part in frames.chunks(STEP) {
            self.meter.hear(part);
        }
        for (heard, power) in self.heard.0.iter().zip(self.meter.power) {
            heard.store(power.to_bits(), Ordering::Relaxed);
        }
    }
}

/// Decibels that the music gives when its power in a band is `music` and that of the effects `effects`.
fn needed(effects: f32, music: f32, most_db: f32) -> f32 {
    if effects < SILENCE || music < SILENCE {
        return 0.0;
    }
    let above = 10.0 * (effects / music).log10();
    let counts = ((above - DETAIL_DB) / 8.0).clamp(0.0, 1.0);
    (CLEARLY_HEARD_DB - above).clamp(0.0, most_db) * counts
}

impl Effect for Ducker {
    fn process(&mut self, frames: &mut [Frame], _: f64, _: &Info) {
        let share = |seconds: f32| STEP as f32 / SOUND_RATE as f32 / seconds;
        for part in frames.chunks_mut(STEP) {
            self.meter.hear(part);
            for index in 0..BANDS {
                let effects = f32::from_bits(self.heard.0[index].load(Ordering::Relaxed));
                let wanted = needed(effects * self.ratio, self.meter.power[index], self.most_db);
                let given = &mut self.given[index];
                *given += (wanted - *given) * share(if wanted > *given { 0.008 } else { 0.25 });
                if wanted == 0.0 && *given < 0.01 {
                    // The music is again as recorded, bit by bit.
                    *given = 0.0;
                }
                let strength = 10.0_f32.powf(-*given / 40.0);
                let k = 1.0 / (SHARPNESS * strength);
                let added = k * (strength * strength - 1.0);
                let band = &mut self.bands[index];
                for frame in part.iter_mut() {
                    *frame += band.next(*frame, k) * added;
                }
                band.rest();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira::info::MockInfoBuilder;

    fn tone(per_second: f32, strength: f32) -> Vec<Frame> {
        let step = per_second * std::f32::consts::TAU / SOUND_RATE as f32;
        (0..48_000).map(|i| Frame::from_mono((i as f32 * step).sin() * strength)).collect()
    }

    /// Decibels that a tone of the music loses while the effects are heard.
    fn given(music: f32, effects: (f32, f32)) -> f32 {
        let (mut asks, mut gives) = ducking(1.0, 1.0, 8.0);
        let info = MockInfoBuilder::new().build();
        let (recorded, mut effects) = (tone(music, 0.2), tone(effects.0, effects.1));
        let mut heard = recorded.clone();
        for (music, effects) in heard.chunks_mut(128).zip(effects.chunks_mut(128)) {
            gives.process(music, 1.0 / 48_000.0, &info);
            asks.process(effects, 1.0 / 48_000.0, &info);
        }
        let power = |frames: &[Frame]| -> f32 {
            frames[24_000..].iter().map(|frame| frame.left * frame.left).sum()
        };
        10.0 * (power(&recorded) / power(&heard)).log10()
    }

    #[test]
    fn the_music_gives_way_only_where_and_when_an_effect_needs_it() {
        assert!(given(500.0, (500.0, 0.2)) > 5.0, "both in the same tones");
        assert!(given(120.0, (4_000.0, 0.2)).abs() < 1.0, "each in its own");
        assert!(given(500.0, (500.0, 0.8)).abs() < 1.0, "it is already heard");
        assert!(given(500.0, (500.0, 0.02)).abs() < 1.0, "only a detail");
        assert_eq!(given(500.0, (500.0, 0.0)), 0.0);
    }
}
