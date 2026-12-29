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

#[cfg(test)]
mod tests {
    use super::*;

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
