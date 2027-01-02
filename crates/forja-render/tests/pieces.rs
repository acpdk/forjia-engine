//! What breaks on a picture. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_pieces::{Cell, Cut, Piece};
use forja_render::{Art, Frame, Image, Item, PlacedPiece, Quality, Renderer};
use forja_schema::{Camera, Look, Projection, Shape, Sun};
use glam::{Quat, Vec3};

const SIDE: u32 = 120;
const TURN: Quat = Quat::from_xyzw(0.36, 0.48, 0.0, 0.8);

fn cut(shape: Shape) -> Cut {
    let size = if shape == Shape::Capsule { [1.4, 2.2, 1.4] } else { [1.6; 3] };
    Cut { shape, size: size.into(), is_flat: false, pieces: 12, seed: 1, hit: None }
}

fn whole(cut: Cut, middle: Vec3) -> Item {
    Item {
        id: 1,
        shape: cut.shape,
        position: middle.into(),
        rotation: TURN.to_array(),
        size: cut.size.into(),
        color: [0.9, 0.4, 0.2],
    }
}

/// Every piece where it was before breaking, but further from `middle` by the share `apart`.
fn pieces(cut: Cut, middle: Vec3, apart: f32) -> Vec<PlacedPiece> {
    let place = |(number, cell): (u32, Option<Cell>)| {
        let cell = cell?;
        let [low, high] = cell.bounds()?;
        let position = middle + TURN * cell.middle()? * (1.0 + apart);
        let (position, size) = (position.into(), (high - low).into());
        let item = Item { id: u64::from(number), position, size, ..whole(cut, middle) };
        Some(PlacedPiece { piece: Piece { cut, number, seconds_left: None }, item })
    };
    (0..).zip(cut.cells()).filter_map(place).collect()
}

/// A floor under a sun with shadows.
fn frame(pieces: Vec<PlacedPiece>, items: Vec<Item>) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 3.0, 5.0], target: [0.0; 3], projection };
    let mut frame = Frame::new(camera, [0.0, 0.0, 1.0]);
    let direction = [0.5, 0.8, 0.3];
    frame.sun =
        Sun { direction, shadows: true, color: [0.7; 3], ambient: [0.2; 3], ..Sun::default() };
    let floor = Item {
        id: 0,
        shape: Shape::Box,
        position: [0.0, -1.6, 0.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        size: [9.0, 0.2, 9.0],
        color: [0.8; 3],
    };
    frame.items = [floor].into_iter().chain(items).collect();
    frame.pieces = pieces;
    frame
}

fn draw(renderer: &Renderer, frame: &Frame) -> Image {
    renderer.render(frame, SIDE, SIDE).unwrap()
}

/// How many pixels are not almost the same.
fn differences(a: &Image, b: &Image) -> usize {
    let pixels = a.rgba.chunks(4).zip(b.rgba.chunks(4));
    let is_other = |(a, b): &(&[u8], &[u8])| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24);
    pixels.filter(is_other).count()
}

#[test]
fn pieces_that_have_not_moved_look_like_the_whole() {
    let renderer = Renderer::new().unwrap();
    for shape in [Shape::Box, Shape::Ball, Shape::Capsule] {
        let cut = cut(shape);
        let expected = draw(&renderer, &frame(Vec::new(), vec![whole(cut, Vec3::ZERO)]));
        let nothing = draw(&renderer, &frame(Vec::new(), Vec::new()));
        let together = draw(&renderer, &frame(pieces(cut, Vec3::ZERO, 0.0), Vec::new()));
        let (seen, wrong) = (differences(&expected, &nothing), differences(&expected, &together));
        // With its shadow. The edges of the round ones are a little further in.
        assert!(seen > 2_000 && wrong * 20 < seen, "{shape:?}: {wrong} of {seen} are wrong");
    }
}

#[test]
fn each_piece_is_where_it_says_and_only_those_that_are_left() {
    let renderer = Renderer::new().unwrap();
    let cut = cut(Shape::Box);
    let nothing = draw(&renderer, &frame(Vec::new(), Vec::new()));
    let seen = |pieces: Vec<PlacedPiece>| {
        differences(&draw(&renderer, &frame(pieces, Vec::new())), &nothing)
    };
    let all = pieces(cut, Vec3::ZERO, 0.0);
    let one = seen(vec![all[3]]);
    assert!(one > 50 && one * 3 < seen(all.clone()), "{one}");
    assert!(seen(pieces(cut, Vec3::ZERO, 0.4)) > seen(all.clone()));
    // It shrinks before it is removed.
    let mut small = all[3];
    small.piece.seconds_left = Some(0.25);
    let half = seen(vec![small]);
    assert!(half > 0 && half * 2 < one, "{half} of {one}");
    small.piece.seconds_left = Some(0.0);
    assert_eq!(seen(vec![small]), 0);
    // Two that broke in the same way are two.
    let aside = Vec3::X * 0.9;
    let two = [pieces(cut, aside, 0.0), pieces(cut, -aside, 0.0)].concat();
    assert!(seen(two) > seen(all) * 3 / 2);
}

#[test]
fn pieces_that_move_are_as_sharp_as_when_they_are_still() {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { breaks: true, ..Art::default() }).unwrap();
    let cut = cut(Shape::Box);
    let look = Look::default();
    let at = |x: f32| {
        let pieces = pieces(cut, Vec3::X * x, 0.3);
        Frame {
            look: Some(look.clone()),
            quality: Quality { steady: true, ..Quality::default() },
            ..frame(pieces, Vec::new())
        }
    };
    for step in 0..20 {
        renderer.render_next(&at(step as f32 * 0.05 - 1.0), SIDE, SIDE).unwrap();
    }
    let moving = renderer.render_next(&at(0.0), SIDE, SIDE).unwrap();
    let still = draw(&renderer, &at(0.0));
    let wrong = differences(&moving, &still);
    let nothing = Frame { look: Some(look.clone()), ..frame(Vec::new(), Vec::new()) };
    let seen = differences(&still, &draw(&renderer, &nothing));
    assert!(wrong * 8 < seen, "{wrong} of {seen} are wrong");
}
