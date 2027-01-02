//! Pictures drawn small and then enlarged.
//!
//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Font;
use forja_render::{Art, Frame, Image, Item, Quality, Renderer};
use forja_schema::{Camera, Look, Pixels, Projection, Shape, Sun, Text, TextPlace};
use glam::Quat;

#[path = "../../forja-assets/tests/letters/mod.rs"]
mod letters;

const SIDE: u32 = 128;

/// Boxes turned in several ways, on blue, seen without perspective.
fn boxes(resolution: f32) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -1.0], projection };
    let sun = Sun { color: [0.0; 3], ambient: [0.6; 3], ..Sun::default() };
    let item = |(x, y, turn): (f32, f32, f32)| Item {
        id: 0,
        shape: Shape::Box,
        position: [x, y, -2.0],
        rotation: Quat::from_rotation_z(turn).to_array(),
        size: [1.2, 1.2, 0.01],
        color: [1.0, 0.8, 0.2],
    };
    let items = [(-1.0, 1.0, 0.1), (1.0, 1.0, 0.4), (-1.0, -1.0, 0.7), (1.0, -1.0, 1.2)].map(item);
    let look = Some(Look { contact_shade: false, ..Look::default() });
    let quality = Quality { resolution, ..Quality::default() };
    Frame { items: items.into(), sun, look, quality, ..Frame::new(camera, [0.02, 0.05, 0.3]) }
}

fn draw(art: &Art, frame: &Frame, side: u32) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer.render(frame, side, side).unwrap()
}

/// The mean difference between two pictures of the same size.
fn difference(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64
}

/// Twice the size, with each new pixel between the four nearest ones.
fn mixed(small: &Image) -> Vec<u8> {
    let read = |x: i32, y: i32, channel: usize| {
        let last = small.width as i32 - 1;
        let (x, y) = (x.clamp(0, last), y.clamp(0, last));
        f32::from(small.rgba[((y * small.width as i32 + x) * 4) as usize + channel])
    };
    let pixel = |x: i32, y: i32, channel| {
        let side = |at: i32| ((at - 1).div_euclid(2), if at % 2 == 0 { 0.75 } else { 0.25 });
        let ((left, right), (top, under)) = (side(x), side(y));
        let row = |y| read(left, y, channel) * (1.0 - right) + read(left + 1, y, channel) * right;
        (row(top) * (1.0 - under) + row(top + 1) * under) as u8
    };
    let side = small.width as i32 * 2;
    let places = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
    places.flat_map(|(x, y)| [0, 1, 2, 3].map(|channel| pixel(x, y, channel))).collect()
}

#[test]
fn a_picture_drawn_small_keeps_its_edges_and_its_colours() {
    let whole = draw(&Art::default(), &boxes(1.0), SIDE);
    let enlarged = draw(&Art::default(), &boxes(0.5), SIDE);
    let blurred = mixed(&draw(&Art::default(), &boxes(1.0), SIDE / 2));
    let (ours, simple) =
        (difference(&enlarged.rgba, &whole.rgba), difference(&blurred, &whole.rgba));
    assert!(ours > 0.0 && ours < simple * 0.75, "{ours} {simple}");
    // Far from the edges nothing changes, but for how each pixel rounds.
    for (x, y) in [(32, 32), (96, 96), (64, 2)] {
        let at = ((y * SIDE + x) * 4) as usize;
        let near = (0..3).all(|it| enlarged.rgba[at + it].abs_diff(whole.rgba[at + it]) <= 1);
        assert!(near, "{x} {y}");
    }
    // Neither darker nor brighter than what there is, as a ring around the edges would be.
    let range = |image: &Image, channel: usize| {
        let values = image.rgba.iter().skip(channel).step_by(4);
        (*values.clone().min().unwrap(), *values.max().unwrap())
    };
    for channel in 0..3 {
        let ((low, high), (least, most)) = (range(&enlarged, channel), range(&whole, channel));
        assert!(
            low + 2 >= least && high <= most.saturating_add(2),
            "{channel}: {low} to {high}, not {least} to {most}"
        );
    }
}

#[test]
fn any_size_and_any_resolution_fill_the_whole_picture() {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art::default()).unwrap();
    for (width, height) in [(1, 1), (3, 200), (201, 67)] {
        for resolution in [0.5, 0.73, 0.999] {
            let mut frame = boxes(resolution);
            frame.items.clear();
            let image = renderer.render(&frame, width, height).unwrap();
            let first = &image.rgba[..4];
            let is_even = |it: &[u8]| it.iter().zip(first).all(|(a, b)| a.abs_diff(*b) <= 1);
            assert!(first[2] > 100 && image.rgba.chunks(4).all(is_even), "{width} {resolution}");
        }
    }
}

#[test]
fn texts_and_pixel_art_keep_every_pixel_at_any_resolution() {
    let fonts = [("font".to_string(), Font::read(letters::letters()).unwrap())].into();
    let art = Art { fonts, ..Art::default() };
    let with_text = |resolution| {
        let text = Text {
            text: "oo".to_string(),
            font: "font".to_string(),
            place: TextPlace::TopLeft,
            offset: [0.0; 2],
            size: 0.2,
            color: [1.0; 3],
            outline: None,
        };
        let mut frame = Frame { texts: vec![text], ..boxes(resolution) };
        frame.items.clear();
        draw(&art, &frame, SIDE).rgba
    };
    let (small, whole) = (with_text(0.5), with_text(1.0));
    let is_same = small.iter().zip(&whole).all(|(a, b)| a.abs_diff(*b) <= 1);
    assert!(is_same && whole.chunks(4).any(|it| it[0] == 255), "the text is as sharp");

    let pixels = Some(Pixels { width: 64, height: 64, palette: Vec::new() });
    let art = Art { pixels, ..Art::default() };
    let [small, whole] = [0.5, 1.0].map(|it| draw(&art, &boxes(it), SIDE).rgba);
    assert!(small == whole, "pixel art");
}
