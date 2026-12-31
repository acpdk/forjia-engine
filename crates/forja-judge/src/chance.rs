use std::f32::consts::TAU;

use glam::Vec3;

/// Numbers that look random and are always the same for the same place and turn: PCG32.
pub(crate) struct Chance {
    state: u64,
    step: u64,
}

impl Chance {
    pub(crate) fn new(place: u64, turn: u64) -> Self {
        let mut chance = Self { state: 0, step: mix(place) | 1 };
        chance.bits();
        chance.state = chance.state.wrapping_add(mix(turn ^ 0x9e37_79b9_7f4a_7c15));
        chance.bits();
        chance
    }

    fn bits(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(self.step);
        let mixed = (((old >> 18) ^ old) >> 27) as u32;
        mixed.rotate_right((old >> 59) as u32)
    }

    /// Whether something that happens this part of the times does. What is sure takes no number, so that the
    /// order of what a ray passes through does not change the rest of its way.
    pub(crate) fn is_in(&mut self, part: f32) -> bool {
        part >= 1.0 || part > 0.0 && self.part() < part
    }

    /// From 0 to less than 1.
    pub(crate) fn part(&mut self) -> f32 {
        (self.bits() >> 8) as f32 / 16_777_216.0
    }

    /// A direction around `normal`, more often the more it faces it, as light on a surface counts.
    pub(crate) fn around(&mut self, normal: Vec3) -> Vec3 {
        let (radius, angle) = (self.part().sqrt(), self.part() * TAU);
        let (x, y) = (radius * angle.cos(), radius * angle.sin());
        let (across, up) = normal.any_orthonormal_pair();
        (across * x + up * y + normal * (1.0 - radius * radius).max(0.0).sqrt()).normalize()
    }
}

fn mix(number: u64) -> u64 {
    let a = (number ^ (number >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let b = (a ^ (a >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    b ^ (b >> 31)
}
