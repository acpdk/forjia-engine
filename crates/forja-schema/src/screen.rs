use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Diagnostic, Scene};

/// Largest number of a shape.
const MAX_PART: u32 = 10_000;

/// The shapes that the picture may have. Each one is a width and a height, such as `[16, 9]`: only
/// their proportion matters. A screen between both is filled. In any other, the picture is as large
/// as fits, with black bars around. With the same shape twice, every player sees the same part of
/// the level.
///
/// The texts and menus stay in the picture. The buttons and sticks of a touch screen stay at the
/// corners of the screen, over the bars too.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    /// A narrower screen has bars above and below.
    #[schemars(inner(range(min = 1, max = MAX_PART)))]
    pub narrowest: [u32; 2],
    /// A wider screen has bars at the sides.
    #[schemars(inner(range(min = 1, max = MAX_PART)))]
    pub widest: [u32; 2],
}

impl Screen {
    /// The largest picture of an allowed shape that fits in `size`, to the nearest pixel.
    pub fn fit(&self, (width, height): (u32, u32)) -> (u32, u32) {
        let most_width = f64::from(height) * proportion(self.widest);
        let most_height = f64::from(width) / proportion(self.narrowest);
        let cut = |side: u32, most: f64| side.min(most.round() as u32).max(1);
        (cut(width, most_width), cut(height, most_height))
    }

    fn validate(&self, found: &mut Vec<Diagnostic>) {
        let before = found.len();
        for (name, shape) in [("narrowest", self.narrowest), ("widest", self.widest)] {
            if !shape.iter().all(|part| (1..=MAX_PART).contains(part)) {
                found.push(Diagnostic::new(
                    "bad_screen_shape",
                    format!("screen.{name}"),
                    format!("both numbers must be from 1 to {MAX_PART}"),
                    "Write a width and a height, such as [16, 9].",
                ));
            }
        }
        if found.len() == before && proportion(self.narrowest) > proportion(self.widest) {
            found.push(Diagnostic::new(
                "crossed_screen_shapes",
                "screen",
                "`narrowest` is wider than `widest`",
                "Exchange them, or give both the same shape.",
            ));
        }
    }
}

/// How many times its height a shape is wide.
fn proportion([width, height]: [u32; 2]) -> f64 {
    f64::from(width) / f64::from(height)
}

impl Scene {
    pub(crate) fn check_screen(&self, found: &mut Vec<Diagnostic>) {
        let Some(screen) = &self.screen else { return };
        screen.validate(found);
        if self.pixels.is_some() {
            found.push(Diagnostic::new(
                "screen_with_pixels",
                "screen",
                "the picture of a pixel art level already has the shape of `pixels`",
                "Remove `screen`, and choose the shape with the width and height of `pixels`.",
            ));
        }
    }
}

impl Scene {
    /// The share of the width and height of a window that the picture covers, in its middle.
    pub fn share_of_window(&self, window: (u32, u32)) -> [f32; 2] {
        let (width, height) = match (&self.pixels, &self.screen) {
            (Some(pixels), _) => {
                let times = |part: u32, whole: u32| part.checked_div(whole).unwrap_or_default();
                let times =
                    times(window.0, pixels.width).min(times(window.1, pixels.height)).max(1);
                (pixels.width.saturating_mul(times), pixels.height.saturating_mul(times))
            }
            (None, Some(screen)) => screen.fit(window),
            (None, None) => window,
        };
        let share = |part: u32, whole: u32| part as f32 / whole.max(1) as f32;
        [share(width.max(1), window.0), share(height.max(1), window.1)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_which_share_of_a_window_the_picture_covers() {
        let scene = |more: &str| -> Scene {
            let more = if more.is_empty() { String::new() } else { format!(", {more}") };
            serde_json::from_str(&format!(
                r#"{{"format": 2, "seed": 1, "background": [0, 0, 0], "entities": [], "camera": {{
                "position": [0, 0, 1], "target": [0, 0, 0],
                "projection": {{"kind": "orthographic", "height": 1}}}}{more}}}"#
            ))
            .unwrap()
        };
        let whole = scene("");
        assert_eq!(whole.share_of_window((700, 300)), [1.0, 1.0]);
        let wide = scene(r#""screen": {"narrowest": [16, 9], "widest": [16, 9]}"#);
        assert_eq!(wide.share_of_window((3_200, 900)), [0.5, 1.0]);
        assert_eq!(wide.share_of_window((1_600, 1_800)), [1.0, 0.5]);
        let small = scene(r#""pixels": {"width": 320, "height": 180}"#);
        assert_eq!(small.share_of_window((800, 720)), [0.8, 0.5]);
        assert_eq!(small.share_of_window((160, 90)), [2.0, 2.0], "its middle is seen");
        assert!(small.share_of_window((0, 0)).iter().all(|it| it.is_finite()));
    }

    #[test]
    fn a_picture_fills_the_screens_between_both_shapes_and_fits_in_the_others() {
        let screen = Screen { narrowest: [4, 3], widest: [16, 9] };
        for (size, expected) in [
            ((1920, 1080), (1920, 1080)),
            ((1024, 768), (1024, 768)),
            ((1280, 800), (1280, 800)),
            ((3440, 1440), (2560, 1440)),
            ((1080, 2400), (1080, 810)),
            ((1, 5000), (1, 1)),
            ((5000, 1), (2, 1)),
            ((u32::MAX, 3), (5, 3)),
        ] {
            assert_eq!(screen.fit(size), expected, "{size:?}");
        }
    }

    #[test]
    fn with_one_shape_every_picture_has_it_and_touches_two_sides_of_the_screen() {
        let screen = Screen { narrowest: [16, 9], widest: [16, 9] };
        for (width, height) in (1..200).flat_map(|x| (1..200).map(move |y| (x * 7, y * 5))) {
            let (wide, high) = screen.fit((width, height));
            assert!(wide == width || high == height, "{width} x {height}: {wide} x {high}");
            assert!(wide <= width && high <= height, "{width} x {height}: {wide} x {high}");
            let (exact_wide, exact_high) =
                (f64::from(high) * 16.0 / 9.0, f64::from(wide) * 9.0 / 16.0);
            let is_near = (f64::from(wide) - exact_wide).abs() <= 0.5
                || (f64::from(high) - exact_high).abs() <= 0.5;
            assert!(is_near, "{width} x {height}: {wide} x {high}");
        }
    }
}
