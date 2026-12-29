//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use forja_render::{Art, Frame, Image, Item, PlacedSprite, Renderer, SheetArt};
use forja_schema::{Animation, Camera, Projection, Shape, Sheet, Sprite, Sun};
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
    Sun { direction, color: [0.8; 3], ambient: [0.1; 3], shadows: true }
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
    frame.sprites = vec![PlacedSprite { sprite, item }];
    let image = draw(&Art { sheets, ..Art::default() }, &frame);
    let light = at(&image, 3.0, 0.0);
    assert!(at(&image, -0.5, -1.5) < light - 60, "under the solid half");
    assert_eq!(at(&image, 0.5, -1.5), light, "under the hole");
}

/// How many metres the edge of a shadow takes to go from dark to light, cast by the end of a long board
/// that is so high.
fn edge_from(height: f32) -> f32 {
    let board = item(Shape::Box, [-4.0, height, 0.0], [8.0, 0.1, 8.0]);
    let mut frame = from_above(sun([1.0, 1.0, 0.0]), vec![floor(60.0), board]);
    // It shows 1 metre around where the end of the shadow falls, without the board between.
    frame.camera.position = [-height, 0.5, 0.005];
    frame.camera.target = [-height, 0.0, 0.0];
    frame.camera.projection = Projection::Orthographic { height: 1.0 };
    let image = draw(&Art::default(), &frame);
    let row = image.rgba.chunks((image.width * 4) as usize).nth(image.height as usize / 2).unwrap();
    let row: Vec<u8> = row.chunks(4).map(|it| it[0]).collect();
    assert!(row.is_sorted(), "from the shadow to the light: {row:?}");
    let (dark, light) = (row[0], row[row.len() - 1]);
    assert!(light > dark + 60, "{light} {dark}");
    let between = row.iter().filter(|it| **it > dark && **it < light).count();
    between as f32 / image.width as f32
}

#[test]
fn the_edge_of_a_shadow_is_softer_the_farther_what_casts_it_is() {
    let [near, middle, far] = [1.0, 2.5, 6.0].map(edge_from);
    // The sun is 0.0093 metres wide for each metre away, and twice so on a floor half way to it.
    assert!(near < middle && middle * 2.0 < far, "{near} {middle} {far}");
    let right = 6.0 * std::f32::consts::SQRT_2 * 0.0093 * std::f32::consts::SQRT_2;
    assert!((far / right - 1.0).abs() < 0.2, "{far} {right}");
}

#[test]
fn soft_edges_do_not_shake_when_the_camera_moves() {
    let leaves = (0..90_u8).map(|index| {
        let index = f32::from(index);
        let part = |by: f32| (index * by).fract() * 8.0 - 4.0;
        let place = [part(0.618) + 6.0, 4.0 + (index * 0.37).fract() * 4.0, part(0.755)];
        item(Shape::Box, place, [0.5, 0.02, 0.3])
    });
    let mut frame = from_above(sun([1.0, 1.0, 0.0]), vec![floor(60.0)]);
    frame.items.extend(leaves);
    frame.camera.projection = Projection::Orthographic { height: 4.0 };
    let from = |by: f32| {
        let mut frame = frame.clone();
        frame.camera.position = [by, 1.0, 0.01];
        frame.camera.target = [by, 0.0, 0.0];
        draw(&Art::default(), &frame)
    };
    let first = from(0.0);
    let pixel = 4.0 / first.height as f32;
    let light = first.rgba.iter().step_by(4).max().unwrap();
    let soft = first.rgba.iter().step_by(4).filter(|it| *it + 10 < *light).count();
    assert!(soft > first.rgba.len() / 40, "there are shadows: {soft}");
    for step in [1_u8, 2, 5, 11, 17] {
        let moved = from(f32::from(step) * pixel);
        let width = first.width as usize * 4;
        let by = usize::from(step) * 4;
        let rows = first.rgba.chunks(width).zip(moved.rgba.chunks(width));
        let pairs = rows.flat_map(|(before, after)| before[by..].iter().zip(&after[..width - by]));
        let apart: Vec<u8> = pairs.map(|(a, b)| a.abs_diff(*b)).collect();
        // A pixel of the map at the border of a leaf may be in or out of it by a rounding.
        let (most, many) =
            (apart.iter().max().unwrap(), apart.iter().filter(|it| **it > 2).count());
        let is_steady = *most <= 6 && many * 200 < apart.len();
        assert!(is_steady, "{step} pixels to the right: {most} at most, {many} more than 2");
    }
}

#[test]
fn little_sun_gets_into_a_closed_house_with_thin_walls() {
    let wall = |position, size| item(Shape::Box, position, size);
    let mut items = vec![floor(300.0), wall([0.0, 4.0, 0.0], [8.1, 0.1, 8.1])];
    for side in [-4.0, 4.0] {
        items.push(wall([side, 2.0, 0.0], [0.1, 4.0, 8.1]));
        items.push(wall([0.0, 2.0, side], [8.1, 4.0, 0.1]));
    }
    let projection = Projection::Perspective { fov_degrees: 75.0 };
    let camera = Camera { position: [2.5, 1.7, 2.5], target: [-3.0, 1.4, -3.0], projection };
    let sun = Sun { ambient: [0.0; 3], ..sun([1.0, 2.0, 2.5]) };
    let image = draw(&Art::default(), &Frame { items, sun, ..Frame::new(camera, [0.0; 3]) });
    let light: usize = image.rgba.iter().step_by(4).map(|it| usize::from(*it)).sum();
    // The mean of all the picture. In a world this large, a pixel of the maps is as wide as a wall.
    let mean = light as f32 / (SIDE * SIDE) as f32;
    assert!(mean < 0.05, "{mean}");
}
