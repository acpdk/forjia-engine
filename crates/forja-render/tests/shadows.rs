//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use forja_render::{Art, Frame, Image, Item, PlacedSprite, Renderer, SheetArt};
use forja_schema::{Animation, Camera, Look, Projection, Shape, Sheet, Sprite, Sun};
use glam::Quat;

const SIDE: u32 = 200;

fn item(shape: Shape, position: [f32; 3], size: [f32; 3]) -> Item {
    Item { id: 0, shape, position, rotation: Quat::IDENTITY.to_array(), size, color: [1.0; 3] }
}

/// A floor whose top is at 0.
fn floor(side: f32) -> Item {
    item(Shape::Box, [0.0, -0.5, 0.0], [side, 1.0, side])
}

fn sun(direction: [f32; 3]) -> Sun {
    Sun { direction, color: [0.8; 3], ambient: [0.1; 3], shadows: true, ..Sun::default() }
}

/// A picture from above of 10 metres a side, where up is -z: 20 pixels a metre.
fn from_above(sun: Sun, items: Vec<Item>) -> Frame {
    let projection = Projection::Orthographic { height: 10.0 };
    let camera = Camera { position: [0.0, 20.0, 0.1], target: [0.0, 0.0, 0.0], projection };
    Frame { items, sun, ..Frame::new(camera, [0.0; 3]) }
}

fn draw(art: &Art, frame: &Frame) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

/// How bright the picture is at a place of the floor, in metres.
fn at(image: &Image, x: f32, z: f32) -> u8 {
    let pixel = |metres: f32| (metres * 20.0) as u32 + SIDE / 2;
    let (column, row) = (pixel(x + 5.0) - SIDE / 2, pixel(z + 5.0) - SIDE / 2);
    image.rgba[((row * SIDE + column) * 4) as usize]
}

#[test]
fn a_shadow_falls_away_from_the_sun_and_only_when_asked() {
    // One metre above the floor, and the sun half way between above and the right.
    let cube = item(Shape::Box, [0.0, 2.0, 0.0], [1.0; 3]);
    let mut frame = from_above(sun([1.0, 1.0, 0.0]), vec![floor(30.0), cube]);
    let image = draw(&Art::default(), &frame);
    let (dark, light) = (at(&image, -2.0, 0.0), at(&image, 2.0, 0.0));
    assert!(light > dark + 60, "{light} {dark}");
    // The shadow goes from -3 to -1 metres, and half a metre to each side.
    for (x, z, is_dark) in [
        (-2.8, 0.0, true),
        (-3.2, 0.0, false),
        (-1.2, 0.0, true),
        (-0.8, 0.0, false),
        (-2.0, 0.4, true),
        (-2.0, 0.6, false),
        (-2.0, -0.6, false),
    ] {
        assert_eq!(at(&image, x, z), if is_dark { dark } else { light }, "{x} {z}");
    }
    frame.sun.shadows = false;
    assert_eq!(at(&draw(&Art::default(), &frame), -2.0, 0.0), light);
}

#[test]
fn a_surface_does_not_shade_itself() {
    for direction in [[0.0, 1.0, 0.0], [1.0, 1.0, 0.3], [1.0, 0.3, 0.2], [-0.2, 0.15, 1.0]] {
        for side in [12.0, 400.0] {
            let mut frame = from_above(sun(direction), vec![floor(side)]);
            for is_perspective in [false, true] {
                if is_perspective {
                    frame.camera.position = [0.0, 3.0, 4.0];
                    frame.camera.projection = Projection::Perspective { fov_degrees: 30.0 };
                }
                let image = draw(&Art::default(), &frame);
                let first = image.rgba[..4].to_vec();
                let is_even = image.rgba.chunks(4).all(|it| it[0].abs_diff(first[0]) <= 1);
                assert!(is_even, "{direction:?} {side} {is_perspective}");
            }
        }
    }
}

#[test]
fn the_sun_does_not_come_in_where_the_thin_walls_of_a_closed_house_meet() {
    let wall = |position, size| item(Shape::Box, position, size);
    let items = vec![
        floor(300.0),
        wall([-4.0, 2.0, 0.0], [0.1, 4.0, 8.0]),
        wall([4.0, 2.0, 0.0], [0.1, 4.0, 8.0]),
        wall([0.0, 2.0, -4.0], [8.0, 4.0, 0.1]),
        wall([0.0, 2.0, 4.0], [8.0, 4.0, 0.1]),
        wall([0.0, 4.0, 0.0], [8.1, 0.1, 8.1]),
    ];
    for target in [[4.0, 0.0, 0.0], [4.0, 1.0, -4.0], [-1.0, 1.0, -4.0]] {
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [1.0, 2.0, 2.0], target, projection };
        let sun = Sun { color: [3.0; 3], ambient: [0.0; 3], ..sun([0.5, 1.0, 0.3]) };
        let look = Some(Look { contact_shade: false, ..Look::default() });
        let frame = Frame { items: items.clone(), sun, look, ..Frame::new(camera, [0.0; 3]) };
        let image = draw(&Art::default(), &frame);
        let lit = image.rgba.chunks(4).filter(|it| it[0] > 40).count();
        assert!(lit <= 4, "{target:?}: {lit}");
    }
}

#[test]
fn the_sun_has_a_colour_and_the_rest_of_the_light_too() {
    let cube = item(Shape::Box, [0.0, 2.0, 0.0], [1.0; 3]);
    let mut frame = from_above(sun([1.0, 1.0, 0.0]), vec![floor(30.0), cube]);
    frame.sun.color = [0.8, 0.0, 0.0];
    frame.sun.ambient = [0.0, 0.0, 0.5];
    let image = draw(&Art::default(), &frame);
    let start = ((SIDE / 2 * SIDE + 60) * 4) as usize;
    let blue = image.rgba[start + 2];
    assert!(image.rgba[start] == 0 && blue.abs_diff(188) <= 1, "in the shadow");
    let start = ((SIDE / 2 * SIDE + 180) * 4) as usize;
    assert!(image.rgba[start] > 150 && image.rgba[start + 2] == blue, "in the sun");
}

#[test]
fn a_sprite_casts_the_shadow_of_its_drawing() {
    let clear = [0; 4];
    let image = Texture { width: 2, height: 1, rgba: [[255; 4], clear].concat() };
    let animation = Animation { cells: vec![0], ticks: 1, once: false };
    let sheet = Sheet {
        image: "a.png".to_string(),
        relief: None,
        smooth: false,
        thick: false,
        lit: false,
        cell: [2, 1],
        animations: [("still".to_string(), animation)].into(),
    };
    let sheets = [("a".to_string(), SheetArt { sheet, image, relief: None })].into();
    let sprite =
        Sprite { sheet: "a".to_string(), animation: "still".to_string(), start: 0, flipped: false };
    // It lies flat, 1 metre high; its left half is solid.
    let mut item = item(Shape::Box, [0.0, 1.0, 0.0], [2.0, 2.0, 1.0]);
    item.rotation = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2).to_array();
    let mut frame = from_above(sun([0.0, 1.0, 1.0]), vec![floor(30.0)]);
    frame.sprites =
        vec![PlacedSprite { sprite, item, paint: Default::default(), blocks_light: false }];
    let image = draw(&Art { sheets, ..Art::default() }, &frame);
    let light = at(&image, 3.0, 0.0);
    assert!(at(&image, -0.5, -1.5) < light - 60, "under the solid half");
    assert_eq!(at(&image, 0.5, -1.5), light, "under the hole");
}
