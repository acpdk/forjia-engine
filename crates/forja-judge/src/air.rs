use std::f32::consts::TAU;

use forja_render::Frame;
use glam::Vec3;

use crate::chance::Chance;

/// Fog that leaves 5 % of what is behind it, as the exponent of e: the one of `view.rs`.
const NEARLY_HIDDEN: f32 = 3.0;
/// How much more of its light a fog sends onwards than back, as in `volume.wgsl`.
const ONWARDS: f32 = 0.5;
/// Of the light on a surface that faces it, the part that fog sends to each side.
pub(crate) const TO_EACH_SIDE: f32 = 0.25;
/// Exponents beyond these change nothing that can be seen.
const MOST: f32 = 20.0;

/// The fog of a frame.
pub(crate) struct Air {
    /// The share of the light that it sends on, or its own colour when it is not lit.
    pub(crate) color: Vec3,
    pub(crate) is_lit: bool,
    /// How much of it there is in a metre at a height of 0.
    thick: f32,
    /// The share of a metre in which it gets thinner upwards.
    thinning: f32,
}

impl Air {
    pub(crate) fn of(frame: &Frame) -> Option<Self> {
        let fog = frame.fog.as_ref()?;
        let far = if fog.lit {
            [1.0; 3]
        } else {
            frame.sky.as_ref().map_or(frame.background, |sky| sky.horizon)
        };
        Some(Self {
            color: fog.color.unwrap_or(far).into(),
            is_lit: fog.lit,
            thick: NEARLY_HIDDEN / fog.visibility,
            thinning: fog.height.map_or(0.0, f32::recip),
        })
    }

    /// How much there is in a metre at a place, and how fast it gets thinner along a ray.
    fn along(&self, start: Vec3, toward: Vec3) -> (f32, f32) {
        let thinner = (-start.y * self.thinning).clamp(-MOST, MOST).exp();
        (self.thick * thinner, self.thinning * toward.y)
    }

    /// The share of the light that crosses it along so many metres of a ray.
    pub(crate) fn crossed(&self, start: Vec3, toward: Vec3, far: f32) -> f32 {
        let (thick, thinner) = self.along(start, toward);
        let bend = (thinner * far).max(-MOST);
        let mean = if bend.abs() < 1e-3 { 1.0 - bend / 2.0 } else { (1.0 - (-bend).exp()) / bend };
        (-thick * far * mean).exp()
    }

    /// Metres along a ray to where light leaves it, when this share of it gets farther.
    pub(crate) fn metres_to(&self, start: Vec3, toward: Vec3, share: f32) -> f32 {
        let (thick, thinner) = self.along(start, toward);
        let even = -share.max(f32::MIN_POSITIVE).ln() / thick;
        let bend = thinner * even;
        if bend.abs() < 1e-3 {
            return even * (1.0 + bend / 2.0);
        }
        // Upwards there may not be enough fog left to stop it.
        if bend >= 1.0 { f32::INFINITY } else { -(1.0 - bend).ln() / thinner }
    }
}

/// How much more light goes on than would go to any other side, with the cosine of the angle that it turns:
/// the function of Henyey and Greenstein.
pub(crate) fn turned(cosine: f32) -> f32 {
    let one = 1.0 + ONWARDS * ONWARDS - 2.0 * ONWARDS * cosine;
    (1.0 - ONWARDS * ONWARDS) / (one * one.sqrt())
}

/// A direction from which light comes to a place in the fog, as often as [`turned`] says that it goes on to
/// `toward`.
pub(crate) fn from_before(toward: Vec3, chance: &mut Chance) -> Vec3 {
    let part = (1.0 - ONWARDS * ONWARDS) / (1.0 - ONWARDS + 2.0 * ONWARDS * chance.part());
    let cosine = ((1.0 + ONWARDS * ONWARDS - part * part) / (2.0 * ONWARDS)).clamp(-1.0, 1.0);
    let (radius, angle) = ((1.0 - cosine * cosine).max(0.0).sqrt(), chance.part() * TAU);
    let (across, up) = toward.any_orthonormal_pair();
    (toward * cosine + across * (radius * angle.cos()) + up * (radius * angle.sin())).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_schema::{Camera, Fog, Projection};

    #[test]
    fn light_gets_as_far_as_the_share_that_crosses_says() {
        let projection = Projection::Orthographic { height: 1.0 };
        let camera = Camera { position: [0.0; 3], target: [1.0; 3], projection };
        for height in [None, Some(3.0)] {
            let fog = Fog { visibility: 20.0, color: None, height, lit: true };
            let air = Air::of(&Frame { fog: Some(fog), ..Frame::new(camera.clone(), [0.0; 3]) });
            let air = air.expect("there is fog");
            for toward in [Vec3::X, Vec3::Y, Vec3::NEG_Y, Vec3::new(0.8, 0.6, 0.0)] {
                let start = Vec3::new(1.0, 0.7, 2.0);
                for share in [0.99, 0.6, 0.3] {
                    let far = air.metres_to(start, toward, share);
                    let crossed = air.crossed(start, toward, far.min(1e6));
                    let is_right = (crossed - share).abs() < 1e-3;
                    assert!(is_right || far.is_infinite() && crossed > share, "{crossed} {share}");
                }
            }
        }
    }
}
