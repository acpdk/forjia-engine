//! How much detail the models of a picture lose, so that it is drawn in time however many there are.

use forja_schema::{Camera, Projection};
use glam::Vec3;

use crate::detail::UNSEEN;
use crate::groups::Unseen;
use crate::lamp_shadows::{FACES, LampShadow, MAX_SHADOWS, side_of};
use crate::models::{Loaded, Models};
use crate::sight::{Ball, Sight};
use crate::{Frame, PlacedLamp, PlacedModel, RenderError};

/// Most triangles of the models in one picture, counting for each entity those that it needs at its
/// distance.
pub(crate) const MAX_PICTURE_TRIANGLES: u64 = 50_000_000;
/// Of [`UNSEEN`], how wrong they may be with [`Quality::fine_models`](crate::Quality::fine_models).
const FINE: f32 = 0.25;
/// How much more wrong the models may be each time that they do not fit.
const COARSER: f32 = 1.25;
/// The most wrong that they may be, in pixels. A picture that does not fit then is refused.
const COARSEST: f32 = 32.0;

impl Models {
    /// How wrong the models of `frame` may be, in pixels, so that they are not too many triangles.
    /// Nobody sees it in most pictures. It does not depend on where the camera looks, so nothing
    /// changes when it only turns.
    ///
    /// They fit when they are at most `most` triangles.
    pub(crate) fn mistake_within(
        &self,
        most: u64,
        frame: &Frame,
        sight: &Sight,
    ) -> Result<f32, RenderError> {
        let models = frame.models.iter().filter_map(|it| Some((it, self.loaded(it)?)));
        let models: Vec<_> = models.map(|(it, loaded)| (loaded, Seen::new(it, loaded))).collect();
        let asked = frame.lamps.iter().filter(|it| it.lamp.shadows);
        let side = side_of(asked.clone().count());
        let camera: Box<dyn Fn(Ball) -> Option<f32> + '_> =
            Box::new(|it| Some(pixels_of_camera(&frame.camera, sight, it)));
        let lamps = asked.map(|lamp| -> Box<dyn Fn(Ball) -> Option<f32> + '_> {
            Box::new(move |it| pixels_of_lamp(lamp, side, it))
        });
        let lamps: Vec<_> = lamps.collect();
        let groups = frame.groups.iter().filter_map(|it| Some((it, self.loaded(&it.model)?)));
        let groups: Vec<_> = groups
            .flat_map(|(group, loaded)| {
                let seen = self.groups.of(group, loaded).seen_from(self.eye.get());
                seen.into_iter().map(move |it| (loaded, it))
            })
            .collect();
        let of_eye = |pixels: &dyn Fn(Ball) -> Option<f32>, mistake: f32| {
            let triangles = models.iter().filter_map(|(loaded, seen)| {
                Some(
                    loaded
                        .triangles_with(Unseen::only(mistake / (pixels(seen.ball)? * seen.scale))),
                )
            });
            triangles.fold(0, u64::saturating_add)
        };
        let of_camera = |mistake: f32| {
            // Lamps do not count them yet.
            let of_groups = groups.iter().fold(0_u64, |sum, (loaded, seen)| {
                let each = loaded.triangles_with(seen.unseen(loaded, mistake));
                sum.saturating_add(each.saturating_mul(seen.count()))
            });
            of_eye(&camera, mistake).saturating_add(of_groups)
        };
        let count = |mistake: f32| {
            let of_lamps =
                lamps.iter().map(|it| of_eye(it, mistake).saturating_mul(FACES as u64)).collect();
            of_camera(mistake).saturating_add(most_of_lamps(of_lamps))
        };
        // Most pictures fit so.
        let least = if frame.quality.fine_models { UNSEEN * FINE } else { UNSEEN };
        if count(least) <= most {
            return Ok(least);
        }
        // That is quick, but it takes a lamp near a large model as if it drew all of it six times. When
        // it may not fit, what each map of each lamp draws is counted.
        let maps = frame.lamps.iter().filter(|it| it.lamp.shadows);
        let maps: Vec<Vec<Sight>> = maps
            .map(|lamp| LampShadow::new(lamp, 0, side).maps.map(|it| Sight::new(it.matrix, side)))
            .map(Vec::from)
            .collect();
        let placed = frame.models.iter().filter_map(|it| Some((it, self.loaded(it)?)));
        let placed: Vec<_> = placed.map(|(it, loaded)| (loaded, loaded.placed(it))).collect();
        let count = |mistake: f32| {
            let of_map = |sight: &Sight| {
                let seen = placed.iter().filter(|(_, it)| sight.sees(it.ball));
                let triangles =
                    seen.map(|(loaded, it)| loaded.triangles_of_shadow(it, sight, mistake));
                triangles.fold(0, u64::saturating_add)
            };
            let of_lamp = |maps: &Vec<Sight>| maps.iter().map(of_map).fold(0, u64::saturating_add);
            let of_lamps = most_of_lamps(maps.iter().map(of_lamp).collect());
            of_camera(mistake).saturating_add(of_lamps)
        };
        let mistakes = std::iter::successors(Some(least), |it| Some(it * COARSER));
        let mut mistakes = mistakes.take_while(|it| *it <= COARSEST);
        mistakes.find(|it| count(*it) <= most).ok_or(RenderError::TooMuch)
    }
}

/// Those of the lamps that draw most, because only so many have shadows.
fn most_of_lamps(mut triangles: Vec<u64>) -> u64 {
    triangles.sort_unstable_by(|a, b| b.cmp(a));
    triangles.into_iter().take(MAX_SHADOWS).fold(0, u64::saturating_add)
}

/// Where a model is and how much larger than its file.
struct Seen {
    ball: Ball,
    scale: f32,
}

impl Seen {
    fn new(placed: &PlacedModel, loaded: &Loaded) -> Self {
        Self { ball: loaded.ball_at_rest(placed), scale: loaded.scale_in(placed.item.size) }
    }
}

/// Pixels of a metre of the ball, as if the camera looked at it.
fn pixels_of_camera(camera: &Camera, sight: &Sight, ball: Ball) -> f32 {
    if let Projection::Orthographic { .. } = camera.projection {
        return sight.pixels_of_metre(ball);
    }
    let away = ball.middle.distance(camera.position.into()) - ball.radius;
    if away > 0.0 { sight.scale().1 / away } else { f32::INFINITY }
}

/// Pixels of a metre of the ball in the maps of a lamp, or nothing when its light does not get there.
fn pixels_of_lamp(PlacedLamp { lamp, item }: &PlacedLamp, side: u32, ball: Ball) -> Option<f32> {
    let position = Vec3::from(item.position);
    if !ball.touches(Ball { middle: position, radius: lamp.reach }) {
        return None;
    }
    // Each map looks along an axis, 45 degrees to each side.
    let away = (ball.middle - position).abs().max_element() - ball.radius;
    Some(if away > 0.0 { side as f32 / 2.0 / away } else { f32::INFINITY })
}
