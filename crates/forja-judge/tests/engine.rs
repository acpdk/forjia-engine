//! The light straight from the sun and a lamp, which the engine computes without approximations but for
//! the edges of shadows: two programs that share no code agree. Needs a graphics driver, such as Mesa's
//! software one.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_judge::{Judge, compare, shown};
use forja_render::{Frame, Item, PlacedLamp, Renderer, used_to_light_of};
use forja_schema::{Camera, Colors, Lamp, Look, Projection, Shape, Sun};
use glam::{Quat, Vec3};

fn lit_things() -> Frame {
    let thing = |shape, position, size, color, degrees: f32| Item {
        id: 1,
        shape,
        position,
        rotation: Quat::from_rotation_y(degrees.to_radians()).to_array(),
        size,
        color,
    };
    let projection = Projection::Perspective { fov_degrees: 50.0 };
    let camera = Camera { position: [2.0, 4.0, 8.0], target: [0.0, 0.5, 0.0], projection };
    let color = [0.9, 0.8, 0.6];
    let direction = [0.5, 1.0, 0.3];
    let sun = Sun { direction, color, ambient: [0.0; 3], shadows: true, ..Sun::default() };
    let lamp = Lamp { color: [2.0, 1.0, 0.5], reach: 6.0, shadows: true, ..Lamp::default() };
    let bulb = thing(Shape::Box, [-2.0, 1.5, 1.0], [0.1; 3], [1.0; 3], 0.0);
    Frame {
        sun,
        items: vec![
            thing(Shape::Box, [0.0, -0.5, 0.0], [30.0, 1.0, 30.0], [0.5; 3], 0.0),
            thing(Shape::Box, [0.5, 0.5, 0.0], [1.0; 3], [0.8, 0.3, 0.2], 30.0),
            thing(Shape::Ball, [-1.2, 0.8, -1.0], [1.6; 3], [0.3, 0.4, 0.8], 0.0),
            thing(Shape::Capsule, [2.0, 1.0, -1.0], [0.8, 2.0, 0.8], [0.3, 0.7, 0.3], 0.0),
        ],
        lamps: vec![PlacedLamp { lamp, item: bulb }],
        ..Frame::new(camera, [0.1, 0.2, 0.3])
    }
}

#[test]
fn the_engine_and_the_judge_agree_on_light_that_does_not_bounce() {
    let frame = lit_things();
    let models = BTreeMap::new();
    let (width, height) = (192, 108);
    let right = Judge::new(&frame, &models).picture(width, height, 16);
    let light = Renderer::new().unwrap().light(&frame, width, height).unwrap();
    let light: Vec<Vec3> = light.into_iter().map(Vec3::from).collect();
    let found = compare(&right, [&light, &light], None, 12);
    // Only bounces are missing in the fast one, so it is compared without them.
    let straight = forja_judge::Reference { light: right.direct.clone(), ..right };
    let same = compare(&straight, [&light, &light], None, 12);
    assert!(same.tiles < 1.5, "{} levels", same.tiles);
    assert!((same.brightness - 1.0).abs() < 0.005, "{}", same.brightness);
    assert!(found.tiles > same.tiles * 2.0, "bounces are seen: {}", found.tiles);
}

#[test]
fn the_judge_shows_light_with_the_colours_of_the_engine() {
    let (width, height) = (96, 54);
    let renderer = Renderer::new().unwrap();
    for colors in [None, Some(Colors::Vivid), Some(Colors::Natural)] {
        // Strong enough for the whole tone curve.
        let look = Look { exposure: 3.0, contrast: 1.2, glow: 0.0, colors, ..Look::default() };
        let frame = Frame { look: Some(look), ..lit_things() };
        let light = renderer.light(&frame, width, height).unwrap();
        let picture = renderer.render(&frame, width, height).unwrap();
        let pixels = light.into_iter().zip(picture.rgba.as_chunks::<4>().0);
        let seen = frame.look.as_ref().map(|look| (look, used_to_light_of(&frame)));
        let is_like = |(light, [red, green, blue, _]): (_, &[u8; 4])| {
            let asked = Vec3::from([*red, *green, *blue].map(f32::from));
            (shown(Vec3::from(light), seen) - asked).abs().max_element() < 2.0
        };
        let alike = pixels.filter(|it| is_like(*it)).count();
        // The picture has smooth edges, and its light does not.
        assert!(alike > 96 * 54 * 85 / 100, "{colors:?}, {alike}");
    }
}
