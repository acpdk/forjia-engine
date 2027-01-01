//! The shape of the picture in screens of other shapes.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Font;
use forja_render::{Art, Frame, Image, Item, Quality, Renderer};
use forja_schema::{Camera, Look, Projection, Screen, Shape, Text, TextPlace, TouchMark};

#[path = "../../forja-assets/tests/letters/mod.rs"]
mod letters;

const WIDE: Screen = Screen { narrowest: [16, 9], widest: [16, 9] };
const BLACK: [u8; 4] = [0, 0, 0, 255];

/// A row of balls longer than any screen, with letters in a corner.
fn frame(projection: Projection, look: Option<Look>) -> Frame {
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let items = (-9_i16..=9).map(|index| Item {
        id: 0,
        shape: Shape::Ball,
        position: [f32::from(index), 0.3, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: [0.9; 3],
        color: [0.8, 0.2, 0.1],
    });
    let text = Text {
        text: "o".to_string(),
        font: "font".to_string(),
        place: TextPlace::TopLeft,
        offset: [0.0; 2],
        size: 0.3,
        color: [1.0; 3],
        outline: None,
    };
    let plain = Frame::new(camera, [0.1, 0.3, 0.5]);
    Frame { items: items.collect(), texts: vec![text], look, ..plain }
}

fn renderer(screen: Option<Screen>) -> Renderer {
    let fonts = [("font".to_string(), Font::read(letters::letters()).unwrap())].into();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { fonts, screen, ..Art::default() }).unwrap();
    renderer
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 4].try_into().unwrap()
}

/// Checks that `large` is `small` in its middle and black around.
fn assert_framed(large: &Image, small: &Image) {
    let left = (large.width - small.width) / 2;
    let top = (large.height - small.height) / 2;
    for (x, y) in (0..large.height).flat_map(|y| (0..large.width).map(move |x| (x, y))) {
        let is_inside =
            (left..left + small.width).contains(&x) && (top..top + small.height).contains(&y);
        let expected = if is_inside { pixel(small, x - left, y - top) } else { BLACK };
        assert_eq!(pixel(large, x, y), expected, "{x} {y}");
    }
}

#[test]
fn every_screen_shows_the_same_picture_with_black_around() {
    let free = renderer(None);
    let fixed = renderer(Some(WIDE));
    for (projection, look) in [
        (Projection::Orthographic { height: 4.0 }, None),
        (Projection::Perspective { fov_degrees: 60.0 }, None),
        (Projection::Perspective { fov_degrees: 60.0 }, Some(Look::default())),
    ] {
        let quality = Quality { steady: look.is_some(), ..Quality::default() };
        let frame = Frame { quality, ..frame(projection, look) };
        let alone = free.render(&frame, 160, 90).unwrap();
        assert!(fixed.render(&frame, 160, 90).unwrap() == alone);
        assert_framed(&fixed.render(&frame, 240, 90).unwrap(), &alone);
        assert_framed(&fixed.render(&frame, 160, 200).unwrap(), &alone);
        let wider = free.render(&frame, 240, 90).unwrap();
        assert_ne!(pixel(&wider, 2, 45), BLACK, "without limits a wide screen is filled");
    }
}

#[test]
fn a_screen_between_both_shapes_is_filled() {
    let between = renderer(Some(Screen { narrowest: [1, 1], widest: [2, 1] }));
    let frame = frame(Projection::Orthographic { height: 4.0 }, None);
    let free = renderer(None);
    for (width, height) in [(90, 90), (140, 90), (180, 90)] {
        let same = free.render(&frame, width, height).unwrap();
        assert!(between.render(&frame, width, height).unwrap() == same, "{width}");
    }
}

#[test]
fn touch_buttons_stay_at_the_corners_of_the_screen_over_the_bars() {
    let fixed = renderer(Some(WIDE));
    let frame = frame(Projection::Orthographic { height: 4.0 }, None);
    let button =
        TouchMark { centre: [20.0, 70.0], radius: 15.0, knob: None, is_held: true, label: None };
    let with = fixed.render_with(&frame, &[button], 240, 90).unwrap();
    let without = fixed.render(&frame, 240, 90).unwrap();
    assert_eq!(pixel(&without, 20, 70), BLACK);
    assert_ne!(pixel(&with, 20, 70), BLACK);
    assert_eq!(pixel(&with, 200, 70), pixel(&without, 200, 70));
}
