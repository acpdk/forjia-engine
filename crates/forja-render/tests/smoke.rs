//! The smoke that fills rooms. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{
    Art, Frame, Image, Item, PlacedEffect, PlacedHole, PlacedLamp, PlacedSmoke, Quality, Renderer,
};
use forja_schema::{Camera, Effect, Emitter, Lamp, Look, Projection, Shape, Sun};
use glam::Quat;
use serde_json::json;

const SIDE: u32 = 96;
const DEEP: Projection = Projection::Perspective { fov_degrees: 60.0 };
const FLAT: Projection = Projection::Orthographic { height: 10.0 };
const BLACK: [f32; 3] = [0.0; 3];

fn cuboid(position: [f32; 3], size: [f32; 3], color: [f32; 3]) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 0, shape: Shape::Box, position, rotation, size, color }
}

/// A cube of 4 metres in the middle, full but for a border.
fn smoke() -> PlacedSmoke {
    let is_edge = |it: u32| !(2..18).contains(&it);
    let amounts = (0..20_u32.pow(3)).map(|index| {
        let place = [index % 20, index / 20 % 20, index / 400];
        if place.into_iter().any(is_edge) { 0 } else { 255 }
    });
    PlacedSmoke {
        corner: [-2.5; 3],
        side: 0.25,
        size: [20; 3],
        amounts: amounts.collect(),
        strength: 1.0,
        visibility: 1.0,
        color: [1.0; 3],
    }
}

/// From 10 metres before the middle, in front of a red wall, with the same light on every side.
fn frame(projection: Projection, smokes: Vec<PlacedSmoke>) -> Frame {
    let camera = Camera { position: [0.0, 0.0, 10.0], target: [0.0; 3], projection };
    let sun = Sun {
        direction: [0.0, 1.0, 0.0],
        color: BLACK,
        ambient: [1.0; 3],
        shadows: true,
        ..Sun::default()
    };
    let items = vec![cuboid([0.0, 0.0, -5.0], [40.0, 40.0, 0.1], [1.0, 0.0, 0.0])];
    Frame { items, sun, smokes, ..Frame::new(camera, BLACK) }
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

/// A place of the picture, from 0 to 1 to the right and down.
fn at(image: &Image, right: f32, down: f32) -> [u8; 3] {
    let [x, y] = [right, down].map(|it| (it * SIDE as f32) as u32);
    let start = ((y * SIDE + x) * 4) as usize;
    [image.rgba[start], image.rgba[start + 1], image.rgba[start + 2]]
}

const MIDDLE: [f32; 2] = [0.5; 2];

fn middle(frame: &Frame) -> [u8; 3] {
    at(&draw(frame), MIDDLE[0], MIDDLE[1])
}

const WALL: [u8; 3] = [255, 0, 0];

#[test]
fn smoke_hides_what_is_behind_it_and_nothing_else() {
    for projection in [DEEP, FLAT] {
        let mut frame = frame(projection, vec![smoke()]);
        let image = draw(&frame);
        let [red, green, _] = at(&image, 0.5, 0.5);
        assert!(green > 60 && red.abs_diff(green) < 6, "{red} {green}");
        assert_eq!(at(&image, 0.04, 0.5), WALL, "beside it");
        frame.items.push(cuboid([0.0, 0.0, 3.0], [1.0; 3], [0.0, 0.0, 1.0]));
        assert_eq!(middle(&frame), [0, 0, 255], "what is before it");
        frame.items[1].position[2] = 1.0;
        let [_, green, blue] = middle(&frame);
        assert!(green > 10 && blue > green + 40, "a little behind its edge: {green} {blue}");
    }
}

#[test]
fn smoke_is_around_a_camera_inside_it() {
    let mut frame = frame(DEEP, vec![smoke()]);
    frame.camera.position = [0.0, 0.0, 0.5];
    let image = draw(&frame);
    for (x, y) in [(0.5, 0.5), (0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9)] {
        let [red, green, _] = at(&image, x, y);
        assert!(red < green + 30 && green > 20, "{x} {y}: {red} {green}");
    }
}

#[test]
fn a_hole_shows_what_is_behind_only_where_it_is() {
    let mut frame = frame(FLAT, vec![smoke()]);
    let from = [0.0, 0.0, 9.0];
    frame.smoke_holes = vec![PlacedHole { from, to: [0.0, 0.0, -4.0], radius: 0.6 }];
    let image = draw(&frame);
    assert_eq!(at(&image, 0.5, 0.5), WALL);
    let [red, green, _] = at(&image, 0.62, 0.5);
    assert!(red.abs_diff(green) < 6, "beside it: {red} {green}");
    // The last one of many, as the place of an explosion, is seen too.
    let far = PlacedHole { from: [50.0; 3], to: [50.0; 3], radius: 1.0 };
    frame.smoke_holes = vec![far; 100];
    frame.smoke_holes.push(PlacedHole { from: [0.0; 3], to: [0.0; 3], radius: 8.0 });
    assert_eq!(middle(&frame), WALL);
}

#[test]
fn smoke_takes_the_light_of_the_sun_and_the_lamps() {
    let mut frame = frame(DEEP, vec![smoke()]);
    frame.items.clear();
    frame.sun.ambient = BLACK;
    assert_eq!(middle(&frame), BLACK.map(|_| 0), "in the dark");
    let lamp = Lamp { color: [0.0, 9.0, 0.0], reach: 20.0, shadows: true, ..Lamp::default() };
    frame.lamps = vec![PlacedLamp { lamp, item: cuboid([-4.0, 0.0, 1.0], [0.1; 3], BLACK) }];
    let sides = |frame: &Frame| {
        let image = draw(frame);
        [0.36, 0.64].map(|x| i32::from(at(&image, x, 0.5)[1]))
    };
    let [left, right] = sides(&frame);
    assert!(left > right + 40, "a lamp at its left: {left} {right}");
    frame.items = vec![cuboid([-3.0, 0.0, 0.0], [0.1, 20.0, 20.0], BLACK)];
    let [left, _] = sides(&frame);
    assert!(left < 8, "behind a wall: {left}");
    (frame.lamps, frame.items) = (Vec::new(), Vec::new());
    frame.sun = Sun { direction: [1.0, 0.0, 0.2], color: [1.0; 3], ..frame.sun };
    let [left, right] = sides(&frame);
    assert!(right > left + 20, "the sun at its right: {left} {right}");
}

#[test]
fn a_lamp_lights_the_smoke_alike_when_lamps_are_many() {
    let mut frame = frame(DEEP, vec![smoke()]);
    frame.sun.ambient = [0.05; 3];
    let lamp = Lamp { color: [0.0, 30.0, 0.0], reach: 12.0, shadows: true, ..Lamp::default() };
    frame.lamps = vec![PlacedLamp { lamp, item: cuboid([4.0, 0.0, 3.0], [0.0; 3], BLACK) }];
    // Between the lamp and the lower half of the smoke.
    frame.items.push(cuboid([3.0, -2.0, 1.5], [0.2, 4.0, 8.0], BLACK));
    let [few, many] = [false, true].map(|many_lamps| {
        let look = Look { contact_shade: false, ..Look::default() };
        let image = draw(&Frame {
            look: Some(look),
            quality: Quality { steady: true, many_lamps, ..Quality::default() },
            ..frame.clone()
        });
        [0.4, 0.6].map(|down| at(&image, 0.5, down)[1])
    });
    assert!(few[0] > few[1] + 20, "the shadow is seen in it: {few:?}");
    for (few, many) in few.into_iter().zip(many) {
        assert!(few.abs_diff(many) < 8, "{few} {many}");
    }
}

#[test]
fn smoke_that_fades_or_whose_numbers_are_wrong_leaves_the_picture_as_it_was() {
    let clear = draw(&frame(DEEP, Vec::new()));
    let wrong = [
        PlacedSmoke { strength: 0.0, ..smoke() },
        PlacedSmoke { size: [21, 20, 20], ..smoke() },
        PlacedSmoke { size: [0; 3], amounts: Vec::new(), ..smoke() },
        PlacedSmoke { size: [4000, 2, 1], ..smoke() },
        PlacedSmoke { amounts: vec![0; 8000], ..smoke() },
    ];
    for smoke in wrong {
        assert!(draw(&frame(DEEP, vec![smoke])) == clear);
    }
    let red = |strength| middle(&frame(DEEP, vec![PlacedSmoke { strength, ..smoke() }]))[0];
    let [fading, whole] = [0.35, 1.0].map(red);
    assert!(fading > whole + 20, "the wall is seen behind it: {fading} {whole}");
}

#[test]
fn particles_are_seen_before_the_smoke_but_not_behind_it() {
    let effect: Effect = serde_json::from_value(json!({
        "count": 30, "life": 1, "size": [2, 2], "opacity": [1, 1], "color": [[0, 0, 1], [0, 0, 1]]
    }))
    .unwrap();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { effects: [("a".to_string(), effect)].into(), ..Art::default() }).unwrap();
    let mut frame = frame(DEEP, vec![smoke()]);
    (frame.tick, frame.tick_seconds) = (120, 1.0 / 120.0);
    let mut seen = |z| {
        let item = cuboid([0.0, 0.0, z], [0.1; 3], [1.0; 3]);
        let emitter = Emitter { effect: "a".to_string(), start: 0 };
        frame.effects = vec![PlacedEffect { emitter, item, layer: 0, seed: 1, trail: Vec::new() }];
        at(&renderer.render(&frame, SIDE, SIDE).unwrap(), 0.5, 0.5)
    };
    let ([red, _, blue], [_, green, far_blue]) = (seen(4.0), seen(-4.0));
    assert!(red < 20 && blue > 200, "{red} {blue}");
    assert!(green.abs_diff(far_blue) < 6, "{green} {far_blue}");
}

#[test]
fn smoke_is_always_the_same_and_a_steady_look_keeps_it() {
    let mut frame = frame(DEEP, vec![smoke()]);
    let greens = [false, true].map(|steady| {
        frame.look = Some(Look::default());
        frame.quality.steady = steady;
        let image = draw(&frame);
        assert!(draw(&frame) == image);
        at(&image, 0.5, 0.5)[1]
    });
    assert!(greens[0].abs_diff(greens[1]) < 20, "{greens:?}");
}
