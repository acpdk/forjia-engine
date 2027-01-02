use forja_render::Frame;
use glam::Vec3;

use crate::chance::Chance;
use crate::paths::{Judge, MOST_BOUNCES, nudge};
use crate::surface::sky_shares;
use crate::zones::Zones;

/// Something that gives light, whose colour may change without following its light again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// The colour of the sky above, or the light from all sides where there is no sky.
    SkyTop,
    /// The colour of the sky at the horizon.
    SkyHorizon,
    /// The colour that the sky has below the horizon.
    SkyGround,
    /// All that shines by itself, with the colour that it has.
    Glow,
    /// The sun, when it is in this direction of length 1.
    Sun([f32; 3]),
    /// The lamp of this number in the frame.
    Lamp(usize),
}

impl Source {
    /// All of a frame, with the sun in each of these directions.
    pub fn all(frame: &Frame, suns: &[[f32; 3]]) -> Vec<Self> {
        let sky: &[Self] = if frame.sky.is_some() {
            &[Self::SkyTop, Self::SkyHorizon, Self::SkyGround]
        } else {
            &[Self::SkyTop]
        };
        let long = |it: &[f32; 3]| Vec3::from(*it).normalize_or(Vec3::Y).to_array();
        let suns = suns.iter().map(|it| Self::Sun(long(it)));
        let lamps = (0..frame.lamps.len()).map(Self::Lamp);
        sky.iter().copied().chain([Self::Glow]).chain(suns).chain(lamps).collect()
    }

    /// The colour that it has in a frame.
    pub fn color(self, frame: &Frame) -> Vec3 {
        let color = match (self, &frame.sky) {
            (Self::SkyTop, Some(sky)) => sky.top,
            (Self::SkyTop, None) => frame.sun.ambient,
            (Self::SkyHorizon, sky) => sky.as_ref().map_or([0.0; 3], |sky| sky.horizon),
            (Self::SkyGround, sky) => sky.as_ref().map_or([0.0; 3], |sky| sky.ground),
            (Self::Glow, _) => [1.0; 3],
            (Self::Sun(_), _) => frame.sun.color,
            (Self::Lamp(index), _) => frame.lamps.get(index).map_or([0.0; 3], |it| it.lamp.color),
        };
        color.into()
    }

    /// How much of its light arrives from a direction where there is nothing.
    fn share_of_nothing(self, frame: &Frame, toward: Vec3) -> f32 {
        let [top, horizon, ground] = sky_shares(toward);
        match self {
            Self::SkyTop if frame.sky.is_none() => 1.0,
            Self::SkyTop => top,
            Self::SkyHorizon => horizon,
            Self::SkyGround => ground,
            Self::Glow | Self::Sun(_) | Self::Lamp(_) => 0.0,
        }
    }
}

impl Judge<'_> {
    /// As [`Judge::arriving`], apart for each source and as if each one were white: with their colours,
    /// the sum is the same light. With `zones`, each path ends at the first thing that it meets.
    pub fn arriving_each(
        &self,
        (place, normal): (Vec3, Vec3),
        (sources, zones): (&[Source], Option<&Zones>),
        paths: u32,
        seed: u64,
    ) -> Vec<Vec3> {
        let mut found = vec![Vec3::ZERO; sources.len()];
        for turn in 0..u64::from(paths) {
            let mut chance = Chance::new(seed, turn);
            let ray = (place + normal * nudge(place), chance.around(normal));
            self.add_light(ray, (sources, zones), &mut chance, &mut found);
        }
        found.iter_mut().for_each(|it| *it /= paths as f32);
        found
    }

    /// Adds to `found` the light of each source that arrives along a ray, against `toward`.
    pub(crate) fn add_light(
        &self,
        ray: (Vec3, Vec3),
        (sources, zones): (&[Source], Option<&Zones>),
        chance: &mut Chance,
        found: &mut [Vec3],
    ) {
        let end = self.follow_each(ray, sources, zones, chance, found);
        if let (Some((zone, share)), Some(zones)) = (end, zones) {
            zones.add_to(found, zone, share);
        }
    }

    /// The same, but the path ends
    /// at the first of the `zones`: this says which one, and the share of what arrives there that goes on.
    pub(crate) fn follow_each(
        &self,
        (mut start, mut toward): (Vec3, Vec3),
        sources: &[Source],
        zones: Option<&Zones>,
        chance: &mut Chance,
        found: &mut [Vec3],
    ) -> Option<(usize, Vec3)> {
        let mut share = Vec3::ONE;
        for bounce in 0..=MOST_BOUNCES {
            let drawn = |opacity: f32| chance.is_in(opacity);
            let Some(hit) = self.hit(start, toward, false, drawn) else {
                for (source, sum) in sources.iter().zip(&mut *found) {
                    *sum += share * source.share_of_nothing(self.frame, toward);
                }
                return None;
            };
            let eye = -toward;
            for (source, sum) in sources.iter().zip(&mut *found) {
                *sum += share
                    * match source {
                        Source::Glow => hit.surface.glow,
                        _ if hit.surface.is_unlit => Vec3::ZERO,
                        Source::Sun(toward) => self.sun_light(&hit, eye, (*toward).into()),
                        Source::Lamp(index) => {
                            self.lamp_light(&hit, eye, &self.frame.lamps[*index])
                        }
                        Source::SkyTop | Source::SkyHorizon | Source::SkyGround => Vec3::ZERO,
                    };
            }
            if hit.surface.is_unlit {
                return None;
            }
            if let Some(sent) = hit.surface.sent_of_all()
                && let Some(zone) =
                    zones.and_then(|it| it.at(&hit, (hit.place - start).length(), chance))
            {
                return Some((zone, share * sent));
            }
            (start, toward) = self.next(&hit, eye, &mut share, bounce, chance)?;
        }
        None
    }
}
