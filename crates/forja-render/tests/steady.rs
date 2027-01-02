//! Pictures that follow each other and are joined. Needs a graphics driver; on a computer without a
//! graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

#[path = "../../forja-assets/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;

use common::{arm, face};
use forja_assets::{Model, Texture};
use forja_render::{
    Art, Frame, Image, Item, PlacedEffect, PlacedModel, PlacedSprite, Quality, Renderer, SheetArt,
};
use forja_schema::{
    Animation, Camera, Emitter, Look, ModelAnimation, Pixels, Projection, Shape, Sheet, Sprite,
    Sun, parse_scene,
};
use glam::Quat;

const SIDE: u32 = 128;
const STILL: Animation = Animation { cells: Vec::new(), ticks: 1, once: false };

/// 32 pixels a metre, on grey, with the same light everywhere.
fn frame(steady: bool) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let sun = Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() };
    let look = Some(Look { contact_shade: false, ..Look::default() });
    let quality = Quality { steady, ..Quality::default() };
    Frame { sun, look, quality, ..Frame::new(camera, [0.1; 3]) }
}

fn item(id: u64, x: f32, size: [f32; 3]) -> Item {
    let rotation = Quat::from_rotation_z(0.3).to_array();
    Item { id, shape: Shape::Box, position: [x, 0.0, 0.0], rotation, size, color: [0.9; 3] }
}

fn renderer() -> Renderer {
    // A sheet of 4 x 4 squares, white and black.
    let square = |at: u32| [[255, 255, 255, 255], [0, 0, 0, 255]][((at + at / 4) % 2) as usize];
    let image = Texture { width: 4, height: 4, rgba: (0..16).flat_map(square).collect() };
    let animations = [("still".to_string(), Animation { cells: vec![0], ..STILL })].into();
    let sheet = Sheet {
        image: "a.png".to_string(),
        relief: None,
        smooth: false,
        thick: false,
        volume: 0.0,
        lit: false,
        cell: [4, 4],
        animations,
    };
    let mut renderer = Renderer::new().unwrap();
    let art = Art {
        sheets: [("a".to_string(), SheetArt { sheet, image, relief: None })].into(),
        models: [("arm", arm()), ("face", face())]
            .map(|(name, glb)| (name.to_string(), Model::from_glb(&glb.finish()).unwrap()))
            .into(),
        ..Art::default()
    };
    renderer.load(&art).unwrap();
    renderer
}

fn next(renderer: &Renderer, frame: &Frame) -> Image {
    renderer.render_next(frame, SIDE, SIDE).unwrap()
}

/// The mean difference between two pictures.
fn difference(a: &Image, b: &Image) -> f64 {
    let sum: f64 = a.rgba.iter().zip(&b.rgba).map(|(a, b)| f64::from(a.abs_diff(*b))).sum();
    sum / a.rgba.len() as f64
}

/// How far the last picture of 20 that follow each other is from the same one alone.
fn lag(renderer: &Renderer, frame: impl Fn(u16) -> Frame) -> f64 {
    let last = (0..20).map(|step| next(renderer, &frame(step))).last().unwrap();
    difference(&last, &renderer.render(&frame(19), SIDE, SIDE).unwrap())
}

#[test]
fn whatever_moves_is_as_sharp_as_when_it_is_still() {
    let renderer = renderer();
    // It moves 1.6 pixels each time.
    let place = |step| f32::from(step) * 0.05 - 0.5;
    let shape = |id| {
        lag(&renderer, |step| Frame {
            items: vec![item(id, place(step), [0.05, 3.0, 0.1])],
            ..frame(true)
        })
    };
    let sprite = |id| {
        lag(&renderer, |step| {
            let (sheet, animation) = ("a".to_string(), "still".to_string());
            let sprite = Sprite { sheet, animation, start: 0, flipped: false };
            let item = item(id, place(step), [2.0; 3]);
            Frame {
                sprites: vec![PlacedSprite {
                    sprite,
                    item,
                    paint: Default::default(),
                    blocks_light: false,
                }],
                ..frame(true)
            }
        })
    };
    let model = |id, moves: f32, animation: Option<ModelAnimation>| {
        lag(&renderer, move |step| {
            let item = item(id, place(step) * moves, [2.0; 3]);
            let model = PlacedModel {
                model: "arm".to_string(),
                coat: None,
                animation: animation.clone(),
                expression: BTreeMap::new(),
                item,
            };
            Frame { models: vec![model], tick: step.into(), tick_seconds: 0.04, ..frame(true) }
        })
    };
    let shaped = |id| {
        lag(&renderer, |step| {
            let expression = [("shape_2".to_string(), f32::from(step) * 0.05)].into();
            let item = item(id, 0.0, [2.0; 3]);
            let model = PlacedModel {
                model: "face".to_string(),
                coat: None,
                animation: None,
                expression,
                item,
            };
            Frame { models: vec![model], ..frame(true) }
        })
    };
    let seen_from = |step| {
        let mut frame = Frame { items: vec![item(0, 0.0, [0.05, 3.0, 0.1])], ..frame(true) };
        (frame.camera.position[0], frame.camera.target[0]) = (place(step), place(step));
        frame
    };
    assert!(lag(&renderer, seen_from) < 0.6, "when the camera moves");
    let bend = || Some(ModelAnimation { once: true, ..ModelAnimation::new("arm_bend", 0) });
    // The same without saying which thing it is.
    for (name, [known, unknown]) in [
        ("shape", [1, 0].map(shape)),
        ("sprite", [1, 0].map(sprite)),
        ("model", [1, 0].map(|id| model(id, 1.0, None))),
        ("expression", [1, 0].map(shaped)),
        ("pose", [1, 0].map(|id| model(id, 0.0, bend()))),
    ] {
        assert!(known * 1.5 < unknown, "{name}: {known} {unknown}");
    }
}

#[test]
fn fine_detail_stays_while_the_camera_moves() {
    let renderer = renderer();
    // Bars of two pixels, with as much between them.
    let bars: Vec<Item> = (0..48_u8)
        .map(|at| item(at.into(), f32::from(at) * 0.125 - 2.9, [0.0625, 9.0, 0.1]))
        .collect();
    let contrast = |image: &Image| {
        let rows = image.rgba.chunks(SIDE as usize * 4);
        let row = |row: &[u8]| {
            let steps = row.chunks(4).zip(row.chunks(4).skip(1));
            steps.map(|(a, b)| f64::from(a[0].abs_diff(b[0]))).sum::<f64>()
        };
        rows.map(row).sum::<f64>()
    };
    // Four tenths of a pixel each time.
    let seen_from = |step: u16| {
        let mut frame = Frame { items: bars.clone(), ..frame(true) };
        let x = f32::from(step) * 0.0125;
        (frame.camera.position[0], frame.camera.target[0]) = (x, x);
        frame
    };
    let last = (0..20).map(|step| next(&renderer, &seen_from(step))).last().unwrap();
    let alone = renderer.render(&seen_from(19), SIDE, SIDE).unwrap();
    let kept = contrast(&last) / contrast(&alone);
    assert!((0.65..1.1).contains(&kept), "{kept}");
}

#[test]
fn a_line_thinner_than_a_pixel_stays_whole() {
    let renderer = renderer();
    // The weakest row of the line, from 0 when it is missing there.
    let weakest = |steady, moves: f32| {
        let mut picture = None;
        for step in 0..20_u16 {
            let mut frame = frame(steady);
            frame.items = vec![item(1, f32::from(step) * moves, [0.015, 3.0, 0.1])];
            picture = Some(next(&renderer, &frame));
        }
        let picture = picture.unwrap();
        let row = |y: u32| picture.rgba[(y * SIDE * 4) as usize..][..SIDE as usize * 4].to_vec();
        let ground = row(0)[0];
        (30..98).map(|y| row(y).chunks(4).map(|it| it[0]).max().unwrap() - ground).min().unwrap()
    };
    assert!(weakest(false, 0.0) < 5);
    assert!(weakest(true, 0.0) > 20);
    assert!(weakest(true, 0.05) > 20);
}

#[test]
fn flames_are_not_blurred_with_those_of_before() {
    let mut renderer = renderer();
    let scene = include_str!("../../../scripts/pictures/flames.json");
    let effects = parse_scene(scene).unwrap().effects;
    renderer.load(&Art { effects, ..Art::default() }).unwrap();
    let emitter = Emitter { effect: "fire".to_string(), start: 0 };
    let item = Item { position: [0.0, -1.5, 0.0], ..item(1, 0.0, [1.5, 0.1, 1.5]) };
    let effects = vec![PlacedEffect { item, layer: 0, seed: 7, emitter, trail: Vec::new() }];
    let fire = |step: u16| Frame {
        tick: step.into(),
        tick_seconds: 1.0 / 60.0,
        effects: effects.clone(),
        ..frame(true)
    };
    let changes = |a, b| {
        let [a, b] = [a, b].map(|step| renderer.render(&fire(step), SIDE, SIDE).unwrap());
        difference(&a, &b)
    };
    let (late, change) = (lag(&renderer, fire), changes(18, 19));
    // Half more than what changes from one picture to the next, and not more than two.
    assert!(late < change * 1.5, "{late} {change}");
}

#[test]
fn nothing_is_left_where_something_was() {
    let renderer = renderer();
    let wall = |x| Frame { items: vec![item(1, x, [0.6, 9.0, 0.1])], ..frame(true) };
    (0..10_u16).for_each(|step| drop(next(&renderer, &wall(f32::from(step) * 0.2 - 1.0))));
    // Two pictures later there is nothing where it was, beyond the smooth edge.
    let empty = |frame: &Frame| next(&renderer, frame);
    let gone = [empty(&frame(true)), empty(&frame(true))];
    let alone = renderer.render(&frame(true), SIDE, SIDE).unwrap();
    assert!(difference(&gone[1], &alone) < 0.5);
}

#[test]
fn a_steady_picture_alone_has_nothing_of_those_before() {
    let renderer = renderer();
    let frame = Frame { items: vec![item(1, 0.0, [0.05, 3.0, 0.1])], ..frame(true) };
    let first = renderer.render(&frame, SIDE, SIDE).unwrap();
    let mut other = frame.clone();
    other.items[0] = item(1, 0.7, [1.0; 3]);
    (0..3).for_each(|_| drop(next(&renderer, &other)));
    assert!(renderer.render(&frame, SIDE, SIDE).unwrap() == first);
}

#[test]
fn a_steady_look_does_not_change_pixel_art() {
    let draw = |steady| {
        let mut renderer = Renderer::new().unwrap();
        let pixels = Some(Pixels { width: 32, height: 32, palette: Vec::new() });
        renderer.load(&Art { pixels, ..Art::default() }).unwrap();
        let frame = Frame { items: vec![item(1, 0.0, [0.7; 3])], ..frame(steady) };
        [renderer.render(&frame, SIDE, SIDE).unwrap(), next(&renderer, &frame)]
    };
    let [a, b] = [draw(false), draw(true)];
    assert!(a[0] == b[0] && a[1] == b[1]);
}

#[test]
fn the_first_picture_of_a_level_has_nothing_of_the_one_before() {
    let level = |x| Frame { items: vec![item(1, x, [0.6, 3.0, 0.1])], ..frame(true) };
    let first = next(&renderer(), &level(0.5));
    let mut renderer = renderer();
    (0..4).for_each(|_| drop(next(&renderer, &level(-1.0))));
    renderer.load(&Art::default()).unwrap();
    assert_eq!(difference(&next(&renderer, &level(0.5)), &first), 0.0);
}
