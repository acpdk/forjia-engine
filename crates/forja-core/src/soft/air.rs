//! The wind at each place and moment. The same everywhere, because it only adds and multiplies.

use forja_schema::Wind;
use glam::{Vec3, Vec3Swizzles};

/// Metres between two gusts, and between two eddies that shake what the wind holds.
const GUST: f64 = 6.0;
const EDDY: f64 = 0.9;
/// Of the speed of the wind, how fast an eddy goes at most, with the strongest gusts.
const EDDY_SPEED: f32 = 0.7;

/// The air at one moment.
pub(super) struct Air {
    /// Metres per second.
    velocity: Vec3,
    gusts: f32,
    /// How far the wind has gone since the start.
    gone: [f64; 3],
}

impl Air {
    pub(super) fn new(wind: Option<&Wind>, seconds: f64) -> Self {
        let velocity = wind
            .map_or(Vec3::ZERO, |wind| Vec3::from(wind.direction).normalize_or_zero() * wind.speed);
        let gone = velocity.to_array().map(|it| f64::from(it) * seconds);
        Self { velocity, gusts: wind.map_or(0.0, |wind| wind.gusts), gone }
    }

    /// Air that does not move.
    pub(super) fn still() -> Self {
        Self::new(None, 0.0)
    }

    /// Metres per second at `point`.
    pub(super) fn at(&self, point: Vec3) -> Vec3 {
        if self.velocity == Vec3::ZERO || self.gusts == 0.0 {
            return self.velocity;
        }
        // Gusts and eddies go with the wind.
        let [x, y, z] = point.to_array().map(f64::from);
        let [gone_x, gone_y, gone_z] = self.gone;
        let at = |size: f64| [(x - gone_x) / size, (y - gone_y) / size, (z - gone_z) / size];
        let [large, small] = [at(GUST), at(EDDY)];
        let strength = 1.0 + self.gusts * 0.8 * noise(large, 0);
        let eddy = Vec3::from(noises(small, [1, 2, 3]));
        self.velocity * strength + eddy * (self.velocity.length() * self.gusts * EDDY_SPEED)
    }
}

/// Smooth noise from -1 to 1, with a random number at each whole place.
pub(super) fn noise(at: [f64; 3], seed: u32) -> f32 {
    let [noise] = noises(at, [seed]);
    noise
}

/// The [`noise`] of each of `seeds` in the same place, which share most of the work.
fn noises<const COUNT: usize>([x, y, z]: [f64; 3], seeds: [u32; COUNT]) -> [f32; COUNT] {
    let ([left, right], x) = beside(x);
    let ([up, down], y) = beside(y);
    let ([far, near], z) = beside(z);
    let (left, right) = (add(BEGUN, left), add(BEGUN, right));
    let line = |row, layer| (add(add(left, row), layer), add(add(right, row), layer));
    let lines = (line(up, far), line(down, far), line(up, near), line(down, near));
    let mut noises = [0.0; COUNT];
    for (noise, seed) in noises.iter_mut().zip(seeds) {
        let mixed =
            |(left, right)| mix(random(add(left, seed.into())), random(add(right, seed.into())), x);
        let far = mix(mixed(lines.0), mixed(lines.1), y);
        *noise = mix(far, mix(mixed(lines.2), mixed(lines.3), y), z);
    }
    noises
}

/// The whole numbers around `at`, and how much of the second it has, without corners.
fn beside(at: f64) -> ([i64; 2], f32) {
    let cell = at.floor();
    let part = (at - cell) as f32;
    // Beyond the largest whole number it stays there, and the noise is only less random.
    let whole = cell as i64;
    ([whole, whole.wrapping_add(1)], part * part * (3.0 - 2.0 * part))
}

fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

/// The hash of no numbers.
const BEGUN: u64 = 0x2545_f491_4f6c_dd1d;

/// `hash` with one more number in it.
fn add(hash: u64, number: i64) -> u64 {
    let mixed = (hash ^ number.cast_unsigned()).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    mixed ^ (mixed >> 29)
}

/// From -1 to 1, always the same for the same `hash`.
fn random(hash: u64) -> f32 {
    let hash = hash.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    // The upper 16 bits fit exactly.
    (hash >> 48) as f32 / 32_767.5 - 1.0
}

/// How the air pushes a surface of `normal` that goes at `speed`, as an acceleration, for a cloth of
/// 200 grams in a square metre. `seconds` keeps it from turning the cloth around in one step.
pub(super) fn push(air: Vec3, speed: Vec3, normal: Vec3, seconds: f32) -> Vec3 {
    const STRENGTH: f32 = 3.0;
    const ALONG: f32 = 0.25;
    let past = air - speed;
    let against = past.dot(normal);
    let rate = STRENGTH * against.abs();
    normal * (against * rate / (1.0 + rate * seconds)) + (past - normal * against) * ALONG
}

/// The direction of a sheet from its two sides.
pub(super) fn normal_of(across: Vec3, down: Vec3) -> Vec3 {
    (across.yzx() * down.zxy() - across.zxy() * down.yzx()).normalize_or_zero()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_smooth_and_goes_both_ways() {
        let values: Vec<f32> =
            (0..4000).map(|it| noise([f64::from(it) * 0.01, 0.3, -7.6], 1)).collect();
        let largest = |values: &[f32]| values.iter().copied().fold(f32::MIN, f32::max);
        assert!(largest(&values) > 0.4 && largest(&values) <= 1.0, "{}", largest(&values));
        let mean = values.iter().sum::<f32>() / 4000.0;
        assert!(mean.abs() < 0.2, "{mean}");
        for pair in values.windows(2) {
            assert!((pair[0] - pair[1]).abs() < 0.04, "{pair:?}");
        }
    }

    #[test]
    fn noise_keeps_its_bits() {
        let found = [0, 1, 2, 3].map(|seed| noise([12.3, -4.56, 0.789], seed).to_bits());
        assert_eq!(found, [1038365292, 1040643356, 3188345550, 3196002013]);
        let [one, two] = noises([12.3, -4.56, 0.789], [1, 2]).map(f32::to_bits);
        assert_eq!([one, two], [found[1], found[2]]);
    }

    #[test]
    fn the_wind_is_as_the_scene_says_and_still_without_it() {
        let wind = |gusts| Wind { direction: [0.0, 0.0, -3.0], speed: 5.0, gusts };
        let steady = Air::new(Some(&wind(0.0)), 9.0).at(Vec3::ONE);
        assert_eq!(steady, Vec3::new(0.0, 0.0, -5.0));
        assert_eq!(Air::still().at(Vec3::ONE), Vec3::ZERO);
        let at = |seconds| Air::new(Some(&wind(1.0)), seconds).at(Vec3::ONE);
        assert_eq!(at(1.0), at(1.0));
        assert_ne!(at(1.0), at(1.1));
        let mean = (0..2000).map(|it| at(f64::from(it) * 0.37)).sum::<Vec3>() / 2000.0;
        assert!(mean.distance(Vec3::new(0.0, 0.0, -5.0)) < 0.5, "{mean}");
    }
}
