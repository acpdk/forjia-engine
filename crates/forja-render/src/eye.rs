//! The colour of the light that an eye gets used to.
//!
//! White paper looks white in the evening sun and beside a candle, because an eye gets used to the
//! colour of the light. A camera has to guess that colour from the picture, and takes a red wall for
//! red light. The engine knows every light, so it does not guess.

#![allow(clippy::arithmetic_side_effects, reason = "these are matrices of 3 x 3 numbers")]
#![allow(clippy::disallowed_methods, reason = "only the picture depends on it")]

use std::cell::Cell;

use forja_schema::{Colors, Projection};
use glam::{Mat3, Quat, Vec3};

use crate::Frame;

/// How much of the colour of the light goes away. Eyes never get used to all of it, less to light as
/// yellow as that of a lamp, so that an evening is still warm and a night still cold.
const SHARE: f32 = 0.7;
/// The way in which light goes from a cold sky to a candle, as natural logarithms of its red and its
/// blue for each green. An eye gets used to that, and a red or a green light stays what it is.
const WARM: [f32; 2] = [0.56, -0.83];
/// Most that it changes along `WARM`, about that of a warm bulb.
const MOST: f32 = 1.2;
/// Seconds in which it does nine tenths of the change to another light.
const SECONDS: f32 = 3.0;
/// Of the light of the sun and of the sky, what counts inside a room.
const INSIDE: f32 = 0.2;
/// Of light from one side, what a thing gets as a mean of its faces that are lit.
const FROM_A_SIDE: f32 = 0.5;
/// Metres in front of the camera of the place whose light counts.
const AHEAD: f32 = 3.0;
const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// Red, green and blue of sRGB as the three cells of an eye, with the numbers of CIECAM16.
fn to_cells() -> Mat3 {
    let from_srgb = Mat3::from_cols_array(&[
        0.412_4, 0.212_6, 0.019_3, 0.357_6, 0.715_2, 0.119_2, 0.180_5, 0.072_2, 0.950_5,
    ]);
    let cells = Mat3::from_cols_array(&[
        0.401_288, -0.250_268, -0.002_079, 0.650_173, 1.204_414, 0.048_952, -0.051_461, 0.045_854,
        0.953_127,
    ]);
    cells * from_srgb
}

/// The light that arrives in front of the camera, without looking at what stops it.
fn light_of(frame: &Frame) -> Vec3 {
    let sky = frame.sky.as_ref().map_or(Vec3::from(frame.sun.ambient), |sky| {
        (Vec3::from(sky.top) + Vec3::from(sky.horizon) * 2.0 + Vec3::from(sky.ground)) / 4.0
    });
    let camera = Vec3::from(frame.camera.position);
    let toward = Vec3::from(frame.camera.target) - camera;
    let ahead = match frame.camera.projection {
        Projection::Perspective { .. } => toward.clamp_length_max(AHEAD),
        Projection::Orthographic { .. } => toward,
    };
    let place = camera + ahead;
    let lamps = frame.lamps.iter().map(|placed| {
        let distance = Vec3::from(placed.item.position).distance(place);
        let end = 1.0 - (distance / placed.lamp.reach).min(1.0).powi(4);
        Vec3::from(placed.lamp.color) * end * end / distance.max(1.0).powi(2)
    });
    let is_inside = frame.rooms.iter().any(|room| {
        let turned =
            Quat::from_array(room.rotation).inverse() * (camera - Vec3::from(room.position));
        turned.abs().cmple(Vec3::from(room.size) / 2.0).all()
    });
    let outside = sky + Vec3::from(frame.sun.color) * FROM_A_SIDE;
    outside * if is_inside { INSIDE } else { 1.0 } + lamps.sum::<Vec3>() * FROM_A_SIDE
}

/// How warm a light is, along `WARM`. A cold one is under 0.
fn warmth_of(light: Vec3) -> f32 {
    if light.max_element() <= 0.0 {
        return 0.0;
    }
    // The light of a candle has almost no blue.
    let light = light.max(Vec3::splat(light.max_element() / 100.0));
    let [red, blue] = WARM;
    ((light.x / light.y).ln() * red + (light.z / light.y).ln() * blue).clamp(-MOST, MOST)
}

/// What multiplies the light of a picture so that an eye that is used to a light of this `warmth`
/// sees it.
fn used_to(warmth: f32) -> Mat3 {
    if warmth == 0.0 {
        return Mat3::IDENTITY;
    }
    let [red, blue] = WARM;
    let white = Vec3::new((warmth * red).exp(), 1.0, (warmth * blue).exp());
    let white = white / white.dot(LUMINANCE);
    let cells = to_cells();
    let gains = (cells * Vec3::ONE) / (cells * white);
    cells.inverse() * Mat3::from_diagonal(gains) * cells
}

/// How much of the colour of the light goes away in this scene. In a level without perspective and with
/// vivid colours, the colour of the light is one that somebody chose.
fn share_for(frame: &Frame, is_pixel_art: bool) -> f32 {
    let look = frame.look.as_ref();
    let is_flat = matches!(frame.camera.projection, Projection::Orthographic { .. });
    let is_vivid = look.is_some_and(|look| look.colors == Some(Colors::Vivid));
    let usual = if is_flat || is_vivid || is_pixel_art { 0.0 } else { SHARE };
    look.and_then(|look| look.used_to_light).unwrap_or(usual)
}

/// What multiplies the light of a frame that is not pixel art, so that it is seen as in a picture alone.
/// It is for who compares light with what a picture shows.
pub fn used_to_light_of(frame: &Frame) -> Mat3 {
    LightSense::default().follow(frame, false)
}

/// The eye of a game, which gets used to another light little by little.
#[derive(Default)]
pub(crate) struct LightSense {
    /// How warm the light is to which it is used, and the tick of the last picture.
    last: Cell<Option<(f32, u64)>>,
}

impl LightSense {
    /// The next picture is the first one.
    pub(crate) fn forget(&self) {
        self.last.take();
    }

    /// What multiplies the light of `frame`. The first picture is already used to its light.
    pub(crate) fn follow(&self, frame: &Frame, is_pixel_art: bool) -> Mat3 {
        let asked = warmth_of(light_of(frame));
        // A game that went back in time starts again.
        let last =
            self.last.get().and_then(|(last, tick)| Some((last, frame.tick.checked_sub(tick)?)));
        let warmth = last.map_or(asked, |(last, ticks)| {
            let left = 0.1_f32.powf(ticks as f32 * frame.tick_seconds / SECONDS);
            asked + (last - asked) * left
        });
        self.last.set(Some((warmth, frame.tick)));
        used_to(warmth * share_for(frame, is_pixel_art))
    }
}

#[cfg(test)]
mod tests {
    use forja_schema::{Camera, Lamp, Look, Projection, Shape, Sky, Sun};

    use super::*;
    use crate::{Item, PlacedLamp};

    fn lit_by(color: [f32; 3], sky: [f32; 3]) -> Frame {
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -5.0], projection };
        let sky = Some(Sky { top: sky, horizon: sky, ground: sky });
        let sun = Sun { color, ..Sun::default() };
        Frame {
            sun,
            sky,
            tick_seconds: 0.1,
            look: Some(Look::default()),
            ..Frame::new(camera, [0.0; 3])
        }
    }

    /// As far from the way of `WARM` as a light may be: neither warm nor cold.
    const GREEN: [f32; 3] = [0.355, 1.0, 0.497];

    /// How far red and blue are from each other in white paper, as a share.
    fn cast(frame: &Frame, eye: Mat3) -> f32 {
        let paper = eye * light_of(frame);
        paper.x / paper.z
    }

    #[test]
    fn white_is_nearly_white_in_the_evening_and_at_night_and_some_of_the_colour_stays() {
        for (sun, sky) in [([10.0, 7.3, 5.0], [1.0; 3]), ([0.2, 0.27, 0.46], [0.1, 0.13, 0.25])] {
            let frame = lit_by(sun, sky);
            let before = cast(&frame, Mat3::IDENTITY).ln();
            let after = cast(&frame, LightSense::default().follow(&frame, false)).ln();
            assert!((0.15..0.45).contains(&(after / before)), "{before} is now {after}");
        }
    }

    #[test]
    fn white_light_and_a_green_one_stay_as_they_are() {
        for light in [[3.0; 3], GREEN] {
            let frame = lit_by(light, light);
            let seen = LightSense::default().follow(&frame, false) * light_of(&frame);
            assert!(
                seen.abs_diff_eq(light_of(&frame), 0.05 * seen.max_element()),
                "{light:?}: {seen}"
            );
        }
    }

    #[test]
    fn it_gets_used_to_another_light_little_by_little_at_any_rate_of_pictures() {
        let day = lit_by([5.0; 3], [1.0; 3]);
        let mut evening = lit_by([5.0, 3.0, 1.5], [1.0; 3]);
        let alone = LightSense::default().follow(&evening, false);
        let mut after = |ticks: &[u64]| {
            let eye = LightSense::default();
            eye.follow(&day, false);
            let mut last = Mat3::IDENTITY;
            for tick in ticks {
                evening.tick = *tick;
                last = eye.follow(&evening, false);
            }
            last
        };
        assert!(after(&[1]).abs_diff_eq(Mat3::IDENTITY, 0.05), "at once");
        assert!(after(&[10, 20, 30]).abs_diff_eq(after(&[30]), 0.001), "it depends on the rate");
        assert!(after(&[90]).abs_diff_eq(alone, 0.005), "it never arrives");
    }

    #[test]
    fn a_lamp_counts_near_it_and_a_scene_may_ask_for_none_of_it() {
        let mut frame = lit_by([0.0; 3], [0.1; 3]);
        let lamp = Lamp { color: [5.0, 2.1, 0.5], reach: 8.0, ..Lamp::default() };
        let item = |z| Item {
            id: 0,
            shape: Shape::Box,
            position: [0.0, 0.0, z],
            rotation: Quat::IDENTITY.to_array(),
            size: [0.1; 3],
            color: [1.0; 3],
        };
        frame.lamps = vec![PlacedLamp { lamp: lamp.clone(), item: item(-30.0) }];
        assert_eq!(LightSense::default().follow(&frame, false), Mat3::IDENTITY);
        frame.lamps = vec![PlacedLamp { lamp, item: item(-3.0) }];
        assert!(LightSense::default().follow(&frame, false).z_axis.z > 1.3);
        frame.look = Some(Look { used_to_light: Some(0.0), ..Look::default() });
        assert_eq!(LightSense::default().follow(&frame, false), Mat3::IDENTITY);
    }

    #[test]
    fn pixel_art_vivid_colours_and_flat_levels_keep_the_colour_of_the_light() {
        let mut frame = lit_by([5.0, 3.0, 1.5], [1.0; 3]);
        assert_ne!(used_to_light_of(&frame), Mat3::IDENTITY);
        assert_eq!(LightSense::default().follow(&frame, true), Mat3::IDENTITY);
        frame.look = Some(Look { colors: Some(Colors::Vivid), ..Look::default() });
        assert_eq!(used_to_light_of(&frame), Mat3::IDENTITY);
        frame.look = Some(Look::default());
        frame.camera.projection = Projection::Orthographic { height: 4.0 };
        assert_eq!(used_to_light_of(&frame), Mat3::IDENTITY);
    }
}
