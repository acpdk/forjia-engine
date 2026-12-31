//! How far a camera sees things while a level is played, to choose where the four maps of the shadows of
//! the sun go before anybody plays it.
#![allow(clippy::disallowed_methods, reason = "a tool runs it before the game, never a rule")]

use forja_schema::{Fog, Look, Projection};
use glam::Vec2;

use crate::shadows::{MAPS, SIDE, end_of, radius_of};
use crate::{Frame, RenderError, Renderer};

/// Quarters of a power of 2, from `2^-4` metres to 4 kilometres.
const BINS: usize = 64;
/// Pixels of the pictures that it looks at.
const LOOK: (u32, u32) = (320, 180);
/// Height and shape of the pictures of a game, whose pixels the shadows should be as fine as.
const HEIGHT: f32 = 1_080.0;
const ASPECT: f32 = 16.0 / 9.0;
/// Metres at which 5 % of a thing is seen through the fog that measures.
const VISIBILITY: f32 = 1_000.0;
/// How many times coarser than without a rehearsal a shadow may be at any distance, unless it is still finer
/// than `FINE_ENOUGH` pixels of the picture. So a place where no play went never looks bad.
const MOST_COARSER: f32 = 4.0;
const FINE_ENOUGH: f32 = 1.5;

/// How often each distance was seen in the plays of a level.
#[derive(Clone, Debug)]
pub struct SeenDistances {
    pixels: [f64; BINS],
    /// The nearest and furthest that the shadows of any picture reach.
    reach: (f32, f32),
    /// The widest half height that the camera saw at one metre.
    half: f32,
}

/// Where the maps of the sun should end, for `sun.shadow_ends`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowEnds {
    /// Metres from the camera, each further than the one before.
    pub metres: [f32; MAPS - 1],
    /// How much coarser than the picture the shadows are at the distances that were seen, in powers of 2:
    /// without `metres`, and with them.
    pub coarser: [f64; 2],
}

impl Default for SeenDistances {
    fn default() -> Self {
        Self { pixels: [0.0; BINS], reach: (f32::INFINITY, 0.0), half: 0.0 }
    }
}

impl SeenDistances {
    /// Counts how far the camera of `frame` sees each thing, and says whether it could: a camera without
    /// perspective sees everything with the same size.
    ///
    /// # Errors
    /// The same as [`Renderer::render`].
    pub fn look(&mut self, renderer: &Renderer, frame: &Frame) -> Result<bool, RenderError> {
        let Projection::Perspective { fov_degrees } = frame.camera.projection else {
            return Ok(false);
        };
        let half = (fov_degrees.to_radians() / 2.0).tan();
        for metres in depths(renderer, frame, half)? {
            if let Some(count) = self.pixels.get_mut(bin_of(metres)) {
                *count += 1.0;
            }
        }
        if let Some((near, far)) = renderer.sun_reach(frame) {
            self.reach = (self.reach.0.min(near), self.reach.1.max(far));
        }
        self.half = self.half.max(half);
        Ok(true)
    }

    /// The ends with which the shadows are nearest to the pixels that were seen. Nothing if the camera saw
    /// nothing.
    pub fn shadow_ends(&self) -> Option<ShadowEnds> {
        let (near, far) = self.reach;
        let total: f64 = self.pixels.iter().sum();
        if total <= 0.0 || near >= far {
            return None;
        }
        let usual = self.maps(std::array::from_fn(|index| end_of(index, near, far)));
        let marks: Vec<f32> = (0..BINS)
            .map(|bin| start_of(bin as f32))
            .filter(|it| *it > near && *it < far)
            .collect();
        let mut best = (self.coarser(&usual), None);
        for (index, first) in marks.iter().enumerate() {
            for (index, second) in (0_usize..).zip(&marks).skip(index.saturating_add(1)) {
                for third in marks.iter().skip(index.saturating_add(1)) {
                    let maps = self.maps([*first, *second, *third, far]);
                    let coarser = self.coarser(&maps);
                    if coarser < best.0 && self.is_fair(&maps, &usual) {
                        best = (coarser, Some([*first, *second, *third]));
                    }
                }
            }
        }
        let coarser = [self.coarser(&usual), best.0].map(|it| it / total);
        best.1.map(|metres| ShadowEnds { metres, coarser })
    }

    /// Where each map ends, and the metres that its pixels measure.
    fn maps(&self, ends: [f32; MAPS]) -> [(f32, f32); MAPS] {
        let mut start = self.reach.0;
        let half_diagonal = self.half * Vec2::new(ASPECT, 1.0).length();
        ends.map(|end| {
            let pixel = 2.0 * radius_of(start, end, half_diagonal) / SIDE as f32;
            start = end;
            (end, pixel)
        })
    }

    /// How many pixels of the picture one of the shadow covers at a distance.
    fn covers(&self, maps: &[(f32, f32); MAPS], metres: f32) -> f32 {
        let [.., last] = maps;
        let (_, pixel) = maps.iter().find(|(end, _)| metres <= *end).unwrap_or(last);
        pixel * HEIGHT / (2.0 * self.half * metres)
    }

    fn coarser(&self, maps: &[(f32, f32); MAPS]) -> f64 {
        let seen = self.pixels.iter().enumerate().filter(|(_, count)| **count > 0.0);
        seen.map(|(bin, count)| {
            count * f64::from(self.covers(maps, start_of(bin as f32 + 0.5)).log2().max(0.0))
        })
        .sum()
    }

    fn is_fair(&self, maps: &[(f32, f32); MAPS], usual: &[(f32, f32); MAPS]) -> bool {
        let (near, far) = self.reach;
        let middles = (0..BINS).map(|bin| start_of(bin as f32 + 0.5));
        middles.filter(|it| (near..far).contains(it)).all(|metres| {
            let most = (MOST_COARSER * self.covers(usual, metres)).max(FINE_ENOUGH);
            self.covers(maps, metres) <= most
        })
    }
}

fn bin_of(metres: f32) -> usize {
    ((metres.log2() + 4.0) * 4.0).clamp(0.0, BINS as f32 - 1.0) as usize
}

/// The metres at which a bin begins.
fn start_of(bin: f32) -> f32 {
    (bin / 4.0 - 4.0).exp2()
}

/// How far each pixel that shows something is along the look of the camera. A white fog instead of a black
/// one adds the same light to any surface at the same distance, whatever its own light is.
fn depths(renderer: &Renderer, frame: &Frame, half: f32) -> Result<Vec<f32>, RenderError> {
    let (width, height) = LOOK;
    let mut bare = Frame::new(frame.camera.clone(), [0.0; 3]);
    bare.look = Some(Look::default());
    bare.sun.ambient = [0.0; 3];
    bare.sun.color = [0.0; 3];
    bare.items.clone_from(&frame.items);
    bare.models.clone_from(&frame.models);
    bare.groups.clone_from(&frame.groups);
    bare.coats.clone_from(&frame.coats);
    bare.pieces.clone_from(&frame.pieces);
    bare.cloths.clone_from(&frame.cloths);
    bare.maps.clone_from(&frame.maps);
    let mut light = |white: f32| {
        let color = Some([white; 3]);
        bare.fog = Some(Fog { visibility: VISIBILITY, color, height: None, lit: false });
        renderer.light(&bare, width, height)
    };
    let (white, black) = (light(1.0)?, light(0.0)?);
    let size = Vec2::new(width as f32, height as f32);
    let places = (0..height).flat_map(|row| (0..width).map(move |column| (column, row)));
    let depths =
        places.zip(white.iter().zip(&black)).filter_map(|((column, row), (white, black))| {
            let ray = -(1.0 - (white[0] - black[0])).ln() * VISIBILITY / 20_f32.ln();
            let part = (Vec2::new(column as f32, row as f32) + 0.5) / size * 2.0 - 1.0;
            let side = part * Vec2::new(size.x / size.y, 1.0) * half;
            let depth = ray / (1.0 + side.length_squared()).sqrt();
            // Where there is nothing there is no fog either.
            (depth.is_finite() && depth > 0.0).then_some(depth)
        });
    Ok(depths.collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::*;
    use forja_schema::Camera;

    fn seen(distances: &[(f32, f64)], reach: (f32, f32)) -> SeenDistances {
        let mut seen = SeenDistances { reach, half: 0.5, ..SeenDistances::default() };
        for (metres, count) in distances {
            seen.pixels[bin_of(*metres)] += count;
        }
        seen
    }

    #[test]
    fn the_maps_are_finer_where_the_plays_looked() {
        for metres in [2.0, 8.0, 40.0] {
            let seen = seen(&[(metres, 1000.0)], (0.1, 409.6));
            let ends = seen.shadow_ends().unwrap();
            let [first, second, third] = ends.metres;
            assert!(0.1 < first && first < second && second < third && third < 409.6);
            assert!(ends.coarser[1] < ends.coarser[0], "{metres} {ends:?}");
        }
    }

    #[test]
    fn no_distance_gets_much_coarser_although_nobody_looked_there() {
        for metres in [0.5, 3.0, 300.0] {
            let seen = seen(&[(metres, 1000.0)], (0.1, 409.6));
            let usual = seen.maps(std::array::from_fn(|it| end_of(it, 0.1, 409.6)));
            let Some(ends) = seen.shadow_ends() else { continue };
            let [first, second, third] = ends.metres;
            let maps = seen.maps([first, second, third, 409.6]);
            for step in 1..400 {
                let at = step as f32;
                let most = (MOST_COARSER * seen.covers(&usual, at)).max(FINE_ENOUGH);
                // The bins are a fifth wide.
                assert!(seen.covers(&maps, at) <= most * 1.2, "{metres} {at}");
            }
        }
    }

    #[test]
    fn it_sees_how_far_things_are_whatever_their_light_is() {
        let item = |color: [f32; 3], x: f32, away: f32| crate::Item {
            id: 0,
            shape: forja_schema::Shape::Box,
            position: [x, 0.0, -away - 0.5],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [away, 0.9 * away, 1.0],
            color,
        };
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
        let items = vec![item([1.0; 3], -1.0, 2.0), item([0.0; 3], 25.0, 50.0)];
        let mut frame = Frame { items, ..Frame::new(camera, [1.0; 3]) };
        let mut renderer = Renderer::new().unwrap();
        renderer.load(&crate::Art::default()).unwrap();
        let found = depths(&renderer, &frame, (30.0_f32.to_radians()).tan()).unwrap();
        let near =
            |metres: f32| found.iter().filter(|it| (*it / metres - 1.0).abs() < 0.01).count();
        // The background has no distance, and the side of a box little else.
        assert!(found.len() < 320 * 180 * 9 / 10);
        assert!(near(2.0) > 5_000 && near(50.0) > 5_000, "{} {}", near(2.0), near(50.0));
        assert!((near(2.0) + near(50.0)) * 100 > found.len() * 95);
        let mut seen = SeenDistances::default();
        assert!(seen.look(&renderer, &frame).unwrap());
        assert!(seen.reach.0 <= 2.0 && seen.reach.1 >= 50.0);
        frame.camera.projection = Projection::Orthographic { height: 4.0 };
        assert!(!seen.look(&renderer, &frame).unwrap());
    }

    #[test]
    fn nothing_seen_changes_nothing() {
        assert_eq!(SeenDistances::default().shadow_ends(), None);
        assert_eq!(seen(&[], (0.1, 100.0)).shadow_ends(), None);
    }
}
