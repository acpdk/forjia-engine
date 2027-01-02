//! The detail of what is very bright.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Frame, Image, Item, Renderer};
use forja_schema::{Camera, Colors, Look, Projection, Shape, Sun};
use glam::Quat;

/// Enough for the zones, which pictures under 128 pixels do not have.
const SIDE: u32 = 256;

/// A wall with `light` that fills the picture, and on it marks that give `share` of its light back.
fn marked_wall(light: [f32; 3], share: f32, colors: Colors) -> Frame {
    let flat = |position, size, color| Item {
        id: 0,
        shape: Shape::Box,
        position,
        rotation: Quat::IDENTITY.to_array(),
        size,
        color: [color; 3],
    };
    let mut items = vec![flat([0.0, 0.0, -2.0], [9.0, 9.0, 0.001], 1.0)];
    for index in -3_i8..=3 {
        items.push(flat([f32::from(index) * 0.6, 0.0, -1.9], [0.3, 9.0, 0.001], share));
    }
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    let sun = Sun { color: [0.0; 3], ambient: light, ..Sun::default() };
    let look = Look { contact_shade: false, colors: Some(colors), ..Look::default() };
    Frame { items, sun, look: Some(look), ..Frame::new(camera, [0.0; 3]) }
}

fn pixel(image: &Image, x: u32) -> [i32; 3] {
    let start = ((image.height / 2 * image.width + x) * 4) as usize;
    [0, 1, 2].map(|color| i32::from(image.rgba[start + color]))
}

/// The wall and the mark in the middle of the picture.
fn seen(frame: &Frame, side: u32) -> [[i32; 3]; 2] {
    let image = Renderer::new().unwrap().render(frame, side, side).unwrap();
    // The marks are at 0 and 0.6 metres, and the wall is seen between them.
    [pixel(&image, side / 2 + side * 3 / 40), pixel(&image, side / 2)]
}

#[test]
fn what_is_very_bright_keeps_its_detail_and_looks_white() {
    for light in [6.0, 8.0, 11.0] {
        let [wall, mark] = seen(&marked_wall([light; 3], 0.7, Colors::Natural), SIDE);
        // A small picture has only the curve.
        let [plain_wall, plain_mark] = seen(&marked_wall([light; 3], 0.7, Colors::Natural), 64);
        let (now, before) = (wall[1] - mark[1], plain_wall[1] - plain_mark[1]);
        println!("light {light}: {wall:?} {mark:?}, only the curve: {plain_wall:?} {plain_mark:?}");
        assert!(now >= before * 2 && now >= 10, "{light}: {now} and {before}");
        assert!(wall[1] > 235, "{light}: the wall is not white, {wall:?}");
    }
}

#[test]
fn a_wall_without_detail_stays_white_and_more_light_never_makes_it_much_darker() {
    let walls = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 16.0, 40.0]
        .map(|light| seen(&marked_wall([light; 3], 1.0, Colors::Natural), SIDE)[0][1]);
    println!("{walls:?}");
    assert!(walls.windows(2).all(|it| it[1] >= it[0] - 1), "{walls:?}");
}

#[test]
fn ordinary_light_and_vivid_colours_stay_as_the_curve_leaves_them() {
    for (light, colors) in [(0.3, Colors::Natural), (0.9, Colors::Natural), (8.0, Colors::Vivid)] {
        let frame = marked_wall([light, light * 0.8, light * 0.6], 0.7, colors);
        let (large, small) = (seen(&frame, SIDE), seen(&frame, 64));
        // Each pixel rounds its colour in its own place.
        let is_like = large.concat().iter().zip(small.concat()).all(|(a, b)| a.abs_diff(b) <= 1);
        assert!(is_like, "{light} {colors:?}: {large:?} {small:?}");
    }
}

#[test]
fn white_in_a_warm_light_does_not_turn_grey_when_it_gets_darker() {
    let [wall, mark] = seen(&marked_wall([9.0, 7.6, 6.0], 0.6, Colors::Natural), SIDE);
    let warmth = |[red, _, blue]: [i32; 3]| red - blue;
    println!("{wall:?} {mark:?}");
    assert!(warmth(mark) >= warmth(wall) && warmth(mark) > 4, "{wall:?} {mark:?}");
}
