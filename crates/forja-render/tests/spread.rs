//! Shadows, reflections of rooms and bounced light whose work is shared out between pictures. Needs a
//! graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, MOST_SPREAD, PlacedLamp, Quality, Renderer};
use forja_schema::{Camera, Lamp, Look, Projection, Shape, Sun};

/// Pictures in which something moves, and those after it stops. With everything shared out a light takes 0.6
/// seconds to be computed and as many to be shown, and another may have been half done.
const MOVING: u16 = 12;
const PICTURES: u16 = MOVING + 125;

/// A room with a lamp and a red thing that goes through it, and another far away, under the sun. The camera
/// moves too.
fn frame(step: u16, spread: u32) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let along = f32::from(step.min(MOVING)) * 0.1;
    let camera = Camera { position: [along * 0.5, 1.5, 6.0], target: [0.0, 1.0, 0.0], projection };
    let thing = |id, position, size, color| {
        let rotation = [0.0, 0.0, 0.0, 1.0];
        Item { id, shape: Shape::Box, position, rotation, size, color }
    };
    let items = vec![
        thing(1, [0.0, -0.1, 0.0], [40.0, 0.2, 40.0], [0.6; 3]),
        thing(2, [0.0, 1.5, -3.0], [6.0, 3.0, 0.2], [0.2, 0.7, 0.3]),
        thing(3, [along - 1.0, 0.5, 0.0], [1.0; 3], [0.9, 0.1, 0.1]),
        thing(4, [along * 4.0 - 9.0, 2.0, -9.0], [2.0, 4.0, 2.0], [0.7; 3]),
    ];
    let lamp = Lamp { color: [4.0, 3.0, 2.0], reach: 8.0, shadows: true, ..Lamp::default() };
    let at = thing(5, [2.0, 2.5, 1.0], [0.1; 3], [1.0; 3]);
    Frame {
        items,
        rooms: vec![thing(6, [0.0, 1.5, 0.0], [8.0, 3.2, 6.4], [1.0; 3])],
        lamps: vec![PlacedLamp { lamp, item: at }],
        sun: Sun { shadows: true, ..Sun::default() },
        look: Some(Look { bounced_light: true, ..Look::default() }),
        quality: Quality { spread, ..Quality::default() },
        tick: step.into(),
        tick_seconds: 1.0 / 60.0,
        ..Frame::new(camera, [0.3, 0.4, 0.6])
    }
}

fn play(spread: u32) -> Vec<Image> {
    let renderer = Renderer::new().unwrap();
    let draw = |step| {
        let image = renderer.render_next(&frame(step, spread), 96, 72).unwrap();
        // A slow computer asks this before it shares out more.
        let had_work = renderer.had_shared_work();
        assert!(had_work || step >= MOVING || spread > 1, "{step}");
        assert!(!had_work || step + 1 < PICTURES, "it ends");
        image
    };
    (0..PICTURES).map(draw).collect()
}

#[test]
fn work_shared_out_between_pictures_is_hard_to_see_and_ends_the_same() {
    let (whole, shared) = (play(1), play(MOST_SPREAD));
    let mean = |(a, b): (&Image, &Image)| {
        let sum: u32 = a.rgba.iter().zip(&b.rgba).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
        f64::from(sum) / a.rgba.len() as f64
    };
    let apart: Vec<f64> = whole.iter().zip(&shared).map(mean).collect();
    let most = apart.iter().copied().fold(0.0, f64::max);
    assert!((0.001..1.0).contains(&most), "{most} of 255 {apart:?}");
    let (whole, shared) = (whole.last().unwrap(), shared.last().unwrap());
    let wrong = whole.rgba.iter().zip(&shared.rgba).filter(|(a, b)| a != b).count();
    assert_eq!(wrong, 0, "{apart:?}");
}
