//! What the engine decides about how a picture is drawn. No scene and no rule chooses it.

use forja_schema::Projection;

use crate::Frame;

/// The smallest share of the width and height that is worth enlarging: a quarter of the pixels.
pub const LEAST_RESOLUTION: f32 = 0.5;

/// Most lamps with shadows of the other way of lighting a picture.
const MOST_WITH_SHADOWS: usize = crate::lamp_shadows::MAX_SHADOWS;
/// Lamps, with or without shadows, from which listing them for each part of the picture is worth it.
const MOST_LAMPS: usize = 64;

/// How a [`Frame`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// The share of the width and height that is drawn before the picture is enlarged. Texts over the
    /// picture keep every pixel. Pixel art goes without it.
    pub resolution: f32,
    /// Joins each picture with the ones before, so that edges and thin things do not shake, and gives back
    /// most of what a low `resolution` loses. Pixel art goes without it.
    pub steady: bool,
    /// Takes four samples of each pixel and nothing of the pictures before, so that nothing is left behind
    /// what moves. It takes the place of `steady`. Pixel art goes without it. [`Self::of`] does not choose it
    /// yet.
    pub clean: bool,
    /// Lights each pixel only with the lamps that reach it, so that a scene may have hundreds of them, and
    /// up to 128 cast shadows instead of 16.
    pub many_lamps: bool,
    /// Lets the graphics card leave out what something hides. The picture is the same.
    pub skip_hidden: bool,
    /// Pictures among which some work is shared out, from 1 to [`MOST_SPREAD`](crate::MOST_SPREAD): the
    /// shadow maps of the sun that are far away, what rooms reflect and the bounced light. It costs the
    /// same with few pixels, and what stops moving ends the same. Pixel art goes without it.
    pub spread: u32,
    /// Draws the models with a quarter of the mistakes that their distance allows, so that they change little
    /// when the camera comes nearer. It is to compare with; no game needs it.
    pub fine_models: bool,
}

impl Default for Quality {
    /// The plainest way: every pixel once.
    fn default() -> Self {
        Self {
            resolution: 1.0,
            steady: false,
            clean: false,
            many_lamps: false,
            skip_hidden: false,
            spread: 1,
            fine_models: false,
        }
    }
}

impl Quality {
    /// The best for `frame`, whatever the computer: only the resolution follows it, and `play` changes it.
    pub fn of(frame: &Frame) -> Self {
        // Without a look, or with one that keeps the steps of its edges, each pixel is as it was written.
        let steady = frame.look.as_ref().is_some_and(|look| look.smooth_edges) && !is_flat(frame);
        let shadows = frame.lamps.iter().filter(|it| it.lamp.shadows).count();
        let many_lamps = steady && (shadows > MOST_WITH_SHADOWS || frame.lamps.len() > MOST_LAMPS);
        // Nobody has measured yet when `skip_hidden` is faster.
        Self { steady, many_lamps, ..Self::default() }
    }

    /// The same, prepared for what may come: with as much as either has.
    pub(crate) fn with(self, other: Self) -> Self {
        Self {
            resolution: self.resolution.min(other.resolution),
            steady: self.steady || other.steady,
            clean: self.clean || other.clean,
            many_lamps: self.many_lamps || other.many_lamps,
            skip_hidden: self.skip_hidden || other.skip_hidden,
            spread: self.spread.max(other.spread),
            fine_models: self.fine_models || other.fine_models,
        }
    }
}

/// Whether `frame` is of a level of drawings, which are already smooth and would only get blurred.
fn is_flat(frame: &Frame) -> bool {
    let has_drawings =
        !frame.sprites.is_empty() || !frame.maps.is_empty() || !frame.puppets.is_empty();
    let has_depth = !frame.items.is_empty()
        || !frame.coats.is_empty()
        || !frame.models.is_empty()
        || !frame.pieces.is_empty()
        || !frame.cloths.is_empty()
        || !frame.hairs.is_empty();
    let is_seen_flat = matches!(frame.camera.projection, Projection::Orthographic { .. });
    has_drawings && (is_seen_flat || !has_depth)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::{Art, Item, PlacedLamp, PlacedSprite, Renderer};
    use forja_schema::{Camera, Lamp, Look, Pixels, Shape, Sprite};

    const DEEP: Projection = Projection::Perspective { fov_degrees: 60.0 };

    fn item() -> Item {
        let rotation = glam::Quat::from_rotation_z(0.4).to_array();
        let (position, size) = ([0.3, 0.1, 0.0], [1.0, 2.0, 1.0]);
        Item { id: 1, shape: Shape::Box, position, rotation, size, color: [0.8, 0.3, 0.1] }
    }

    fn frame(projection: Projection) -> Frame {
        let camera = Camera { position: [0.0, 1.0, 5.0], target: [0.0; 3], projection };
        let look = Some(Look::default());
        Frame { items: vec![item()], look, ..Frame::new(camera, [0.1; 3]) }
    }

    fn with_lamps(shadows: usize, others: usize) -> Quality {
        let lamp = |at: usize| {
            let lamp = Lamp { shadows: at < shadows, ..Lamp::default() };
            PlacedLamp { lamp, item: item() }
        };
        let lamps = (0..shadows.saturating_add(others)).map(lamp).collect();
        Quality::of(&Frame { lamps, ..frame(DEEP) })
    }

    #[test]
    fn a_scene_with_depth_is_steady_and_drawings_are_not() {
        assert!(Quality::of(&frame(DEEP)).steady);
        assert!(Quality::of(&frame(Projection::Orthographic { height: 4.0 })).steady);
        let hard = Some(Look { smooth_edges: false, ..Look::default() });
        assert!(!Quality::of(&Frame { look: hard, ..frame(DEEP) }).steady);
        assert!(!Quality::of(&Frame { look: None, ..frame(DEEP) }).steady);
        let sprite: Sprite =
            serde_json::from_str(r#"{"sheet": "a", "animation": "still"}"#).unwrap();
        let sprites = vec![PlacedSprite {
            sprite,
            item: item(),
            paint: Default::default(),
            blocks_light: false,
        }];
        let flat = Frame { sprites, ..frame(Projection::Orthographic { height: 4.0 }) };
        assert!(!Quality::of(&flat).steady);
    }

    #[test]
    fn many_lamps_are_chosen_when_there_are_too_many_for_the_other_way() {
        assert!(!with_lamps(16, 10).many_lamps);
        assert!(with_lamps(17, 0).many_lamps && with_lamps(0, 65).many_lamps);
    }

    #[test]
    fn pixel_art_is_the_same_whatever_the_engine_decides() {
        let mut renderer = Renderer::new().unwrap();
        let pixels = Some(Pixels { width: 32, height: 18, palette: Vec::new() });
        renderer.load(&Art { pixels, enlarges: true, ..Art::default() }).unwrap();
        let plain = frame(DEEP);
        let all = Quality {
            resolution: 0.5,
            steady: true,
            clean: true,
            many_lamps: true,
            skip_hidden: true,
            spread: 4,
            fine_models: true,
        };
        let chosen = Frame { quality: all, ..plain.clone() };
        let [plain, chosen] = [plain, chosen].map(|it| renderer.render(&it, 128, 72).unwrap());
        assert!(plain == chosen);
    }
}
