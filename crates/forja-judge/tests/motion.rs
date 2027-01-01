//! What flickers, jumps or leaves a trail in pictures that follow each other, and what only moves. Needs a
//! graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_judge::{Fault, FaultKind, Moment, Motion, motion};
use forja_render::{Art, Frame, Image, Item, Renderer};
use forja_schema::{Camera, Projection, Shape, Sun};

const SIZE: (u32, u32) = (160, 96);
const PICTURES: usize = 14;
const WALL: u64 = 1;
const BOX: u64 = 2;

/// A box that slides in front of a grey wall, 4 pixels to the right in each picture.
fn sliding(picture: usize) -> Frame {
    let thing = |id, position, size, color| Item {
        id,
        shape: Shape::Box,
        position,
        rotation: [0.0, 0.0, 0.0, 1.0],
        size,
        color,
    };
    // 16 pixels in a metre.
    let projection = Projection::Orthographic { height: 6.0 };
    let camera = Camera { position: [0.0, 0.0, 8.0], target: [0.0; 3], projection };
    let across = picture as f32 * 0.25 - 2.0;
    Frame {
        sun: Sun { ambient: [1.0; 3], ..Sun::default() },
        items: vec![
            thing(WALL, [0.0; 3], [20.0, 20.0, 0.1], [0.2; 3]),
            thing(BOX, [across, 0.0, 1.0], [1.0; 3], [0.9, 0.5, 0.1]),
        ],
        ..Frame::new(camera, [0.0; 3])
    }
}

/// What is found when a picture is seen as `fast` changes it, given all the right ones and its number.
fn found(frame: fn(usize) -> Frame, fast: impl Fn(&[Image], usize) -> Image) -> Motion {
    let renderer = Renderer::new().unwrap();
    let frames: Vec<Frame> = (0..PICTURES).map(frame).collect();
    let draw = |it| renderer.render(it, SIZE.0, SIZE.1).unwrap();
    let right: Vec<Image> = frames.iter().map(draw).collect();
    let art = Art::default();
    let moment = |(at, frame)| Moment::new(frame, &art, &fast(&right, at), &right[at]);
    motion(&frames.iter().enumerate().map(moment).collect::<Vec<_>>())
}

/// With the pixels of a square at the top left of the picture changed.
fn with_square(image: &Image, change: impl Fn(usize, u8) -> u8) -> Image {
    let mut image = image.clone();
    for pixel in 0..image.rgba.len() / 4 {
        let (x, y) = (pixel % SIZE.0 as usize, pixel / SIZE.0 as usize);
        if (16..32).contains(&x) && (8..24).contains(&y) {
            image.rgba[pixel * 4..pixel * 4 + 3].iter_mut().for_each(|it| *it = change(x, *it));
        }
    }
    image
}

fn only(found: &Motion, kind: FaultKind) -> &Fault {
    assert!(found.faults.iter().all(|it| it.kind == kind), "{:?}", found.faults);
    found.faults.first().unwrap()
}

/// The place of the square on the wall.
fn is_on_the_square(fault: &Fault) -> bool {
    let place = fault.place.unwrap();
    let [left, top, right, bottom] = fault.pixels;
    fault.thing == Some(WALL)
        && (-4.2..=-2.8).contains(&place.x)
        && (1.3..=2.7).contains(&place.y)
        && left >= 8
        && top <= 8
        && right <= 40
        && bottom <= 32
}

#[test]
fn what_moves_in_the_right_pictures_too_is_no_fault() {
    let same = found(sliding, |right, at| right[at].clone());
    assert!(same.faults.is_empty(), "{:?}", same.faults);
    assert!(same.levels.values().all(|it| *it < 0.1), "{:?}", same.levels);
}

#[test]
fn leaves_that_shake_are_no_fault_but_a_picture_that_shakes_alone_is() {
    let renderer = Renderer::new().unwrap();
    let art = Art::default();
    let shake =
        |at: usize, x: usize, it: u8| it + if (x / 4 + at).is_multiple_of(2) { 30 } else { 0 };
    let judged = |right_shakes: bool| {
        let moments: Vec<Moment> = (0..PICTURES)
            .map(|at| {
                let frame = sliding(at);
                let still = renderer.render(&frame, SIZE.0, SIZE.1).unwrap();
                let shaken = with_square(&still, |x, it| shake(at, x, it));
                Moment::new(&frame, &art, &shaken, if right_shakes { &shaken } else { &still })
            })
            .collect();
        motion(&moments)
    };
    assert!(judged(true).faults.is_empty());
    let alone = judged(false);
    let fault = only(&alone, FaultKind::Flicker);
    assert!(is_on_the_square(fault) && fault.levels > 10.0, "{fault:?}");
    assert!(fault.mover.is_none(), "the box is never there");
}

#[test]
fn what_changes_at_once_is_a_jump_in_its_picture() {
    let jump = |right: &[Image], at: usize| {
        with_square(&right[at], |_, it| if at < 8 { it } else { it + 20 })
    };
    let judged = found(sliding, jump);
    let fault = only(&judged, FaultKind::Jump);
    assert!(is_on_the_square(fault), "{fault:?}");
    assert_eq!(fault.pictures, [8]);
    assert!((15.0..=25.0).contains(&fault.levels), "{fault:?}");
}

#[test]
fn a_trail_is_found_on_what_is_behind_with_the_name_of_what_left_it() {
    let half = |right: &[Image], at: usize| {
        let old = &right[at.saturating_sub(4)].rgba;
        let mixed = right[at].rgba.iter().zip(old).map(|(now, old)| now.midpoint(*old));
        Image { width: SIZE.0, height: SIZE.1, rgba: mixed.collect() }
    };
    let judged = found(sliding, half);
    let trail = judged.faults.iter().find(|it| it.kind == FaultKind::Trail).unwrap();
    assert_eq!((trail.thing, trail.mover), (Some(WALL), Some(BOX)), "{trail:?}");
    assert!(trail.levels > 20.0, "{trail:?}");
}

#[test]
fn a_camera_that_turns_and_goes_is_no_fault() {
    let walking = |picture: usize| {
        let along = picture as f32 * 0.05;
        let projection = Projection::Perspective { fov_degrees: 50.0 };
        let camera =
            Camera { position: [along, 1.0, 8.0], target: [3.0 * along, 0.0, 0.0], projection };
        Frame { camera, ..sliding(picture) }
    };
    let judged = found(walking, |right, at| right[at].clone());
    assert!(judged.faults.is_empty(), "{:?}", judged.faults);
    // The same shift of the whole picture that would be a trail is found too.
    let late = found(walking, |right, at| right[at.saturating_sub(3)].clone());
    assert!(late.faults.iter().any(|it| it.kind == FaultKind::Trail), "{:?}", late.faults);
}

#[test]
fn no_pictures_are_no_fault() {
    assert!(motion(&[]).faults.is_empty());
}
