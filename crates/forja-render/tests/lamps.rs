//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedLamp, PlacedModel, Renderer};
use forja_schema::{Camera, Lamp, Projection, Shape, Sun};

const SIDE: u32 = 200;

/// A white wall of 10 metres seen from the front, 20 pixels a metre, in the dark.
fn wall(lamps: Vec<PlacedLamp>) -> Frame {
    let projection = Projection::Orthographic { height: 10.0 };
    let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
    let sun = Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() };
    let rotation = [0.0, 0.0, 0.0, 1.0];
    let position = [0.0, 0.0, -0.5];
    let size = [10.0, 10.0, 1.0];
    let items = vec![Item { id: 0, shape: Shape::Box, position, rotation, size, color: [1.0; 3] }];
    Frame { items, sun, lamps, ..Frame::new(camera, [0.0; 3]) }
}

fn lamp(position: [f32; 3], color: [f32; 3], reach: f32) -> PlacedLamp {
    let (rotation, size) = ([0.0, 0.0, 0.0, 1.0], [0.0; 3]);
    let item = Item { id: 0, shape: Shape::Box, position, rotation, size, color: [1.0; 3] };
    PlacedLamp { lamp: Lamp { color, reach, ..Lamp::default() }, item }
}

fn with_shadows(mut placed: PlacedLamp) -> PlacedLamp {
    placed.lamp.shadows = true;
    placed
}

/// A box in front of the wall.
fn thing(position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 0, shape: Shape::Box, position, rotation, size, color: [1.0; 3] }
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

/// The colour at a place of the wall, in metres.
fn at(image: &Image, x: f32, y: f32) -> [u8; 3] {
    let pixel = |metres: f32| ((metres + 5.0) * 20.0) as usize;
    let start = (pixel(-y) * SIDE as usize + pixel(x)) * 4;
    image.rgba[start..start + 3].try_into().unwrap()
}

#[test]
fn a_lamp_lights_less_with_distance_and_nothing_beyond_its_reach() {
    let image = draw(&wall(vec![lamp([1.0, 1.0, 1.0], [0.5, 0.0, 0.0], 3.0)]));
    // Half the light at one metre, but for the soft end: 0.5 * (1 - 1/81)^2.
    assert!(at(&image, 1.0, 1.0)[0].abs_diff(186) <= 2, "{:?}", at(&image, 1.0, 1.0));
    let line = [1.0, 0.0, -1.0, -1.7].map(|x| at(&image, x, 1.0)[0]);
    assert!(line.is_sorted_by(|a, b| a > b), "{line:?}");
    assert_eq!(at(&image, -2.0, 1.0), [0; 3]);
    let sides = [(2.0, 1.0), (0.0, 1.0), (1.0, 2.0), (1.0, 0.0)].map(|(x, y)| at(&image, x, y)[0]);
    assert!(sides.iter().all(|it| it.abs_diff(sides[0]) <= 5), "{sides:?}");
}

#[test]
fn lamps_add_up_without_showing_the_tiles_of_the_picture() {
    let places = [[-3.0, 0.0, 1.0], [0.3, 0.0, 1.0], [3.0, 0.0, 1.0]];
    let colors = [[0.4, 0.0, 0.0], [0.0, 0.4, 0.0], [0.0, 0.0, 0.4]];
    let lamps: Vec<_> = (0..3).map(|it| lamp(places[it], colors[it], 4.0)).collect();
    let together = draw(&wall(lamps.clone()));
    let alone: Vec<Image> = lamps.into_iter().map(|it| draw(&wall(vec![it]))).collect();
    // Each one has a channel, so the picture is the three of them put together.
    for (index, byte) in together.rgba.iter().enumerate().filter(|(index, _)| index % 4 < 3) {
        assert_eq!(*byte, alone[index % 4].rgba[index], "{index}");
    }
    // No jump between two pixels, wherever a tile ends.
    let row: Vec<u8> = (0..SIDE).map(|x| together.rgba[((100 * SIDE + x) * 4) as usize]).collect();
    assert!(row.windows(2).all(|it| it[0].abs_diff(it[1]) < 24), "{row:?}");
}

#[test]
fn beside_a_large_lamp_there_is_no_more_light_than_on_it() {
    // The wall is 0.2 metres away from the centre of each one.
    let light = |size: f32| {
        let mut placed = lamp([0.0, 0.0, 0.2], [0.1; 3], 50.0);
        placed.item.size = [size; 3];
        let light = Renderer::new().unwrap().light(&wall(vec![placed]), SIDE, SIDE).unwrap();
        light[(SIDE * SIDE / 2 + SIDE / 2) as usize][0]
    };
    // 0.1 / 0.2², and 0.1 / 1² on a lamp of two metres.
    assert!((light(0.02) - 2.5).abs() < 0.15, "{}", light(0.02));
    assert!((light(2.0) - 0.1).abs() < 0.005, "{}", light(2.0));
}

/// A polished wall of 10 metres as a model.
fn polished() -> Model {
    let corner = |x: f32, y: f32| Vertex {
        position: [x, y, 0.0].into(),
        normal: [0.0, 0.0, 1.0].into(),
        uv: [0.0; 2],
        color: [u16::MAX; 4],
        bones: [0; 4],
        weights: [u16::MAX, 0, 0, 0],
    };
    let vertices = vec![corner(-5.0, -5.0), corner(5.0, -5.0), corner(5.0, 5.0), corner(-5.0, 5.0)];
    let material = Material { metallic: 1.0, roughness: 0.1, ..Material::default() };
    let mesh = Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], material, shifts: Vec::new() };
    let bounds = [[-5.0, -5.0, 0.0].into(), [5.0, 5.0, 0.0].into()];
    Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() }
}

#[test]
fn the_highlight_of_a_lamp_is_as_wide_as_the_lamp() {
    let mut renderer = Renderer::new().unwrap();
    let models = [("polished".to_string(), polished())].into();
    renderer.load(&Art { models, ..Art::default() }).unwrap();
    // The brightest pixel, and how many have at least half of its light.
    let shine = |size: f32, others: usize| {
        let mut placed = lamp([0.013, 0.027, 2.0], [1.0; 3], 50.0);
        placed.item.size = [size; 3];
        let mut frame = wall(vec![placed]);
        frame.items.clear();
        frame.models = vec![PlacedModel {
            model: "polished".to_string(),
            animation: None,
            expression: [].into(),
            coat: None,
            item: thing([0.0; 3], [10.0; 3]),
        }];
        // Beyond some lamps, each pixel looks at them in another way.
        frame.lamps.extend(vec![lamp([0.0, 0.0, 60.0], [0.0; 3], 1.0); others]);
        let light = renderer.light(&frame, SIDE, SIDE).unwrap();
        let most = light.iter().map(|it| it[0]).fold(0.0, f32::max);
        (most, light.iter().filter(|it| it[0] > most / 2.0).count())
    };
    for others in [0, 100] {
        let (small, large) = (shine(0.02, others), shine(1.0, others));
        assert!(large.0 < small.0 / 20.0, "{others}: {small:?} {large:?}");
        assert!(large.1 > small.1 * 10, "{others}: {small:?} {large:?}");
    }
}

#[test]
fn a_lamp_behind_a_surface_does_not_light_it() {
    assert_eq!(at(&draw(&wall(vec![lamp([0.0, 0.0, -3.0], [9.0; 3], 9.0)])), 0.0, 0.0), [0; 3]);
}

#[test]
fn a_thing_stops_the_light_of_a_lamp_only_when_asked() {
    // A box of a metre halfway to the wall leaves a shadow of a bit more than two.
    let light = lamp([0.0, 0.0, 4.0], [3.0; 3], 20.0);
    let scene = |light: PlacedLamp| {
        let mut frame = wall(vec![light]);
        frame.items.push(thing([0.0, 1.0, 2.0], [1.0, 1.0, 0.1]));
        draw(&frame)
    };
    let (without, with) = (scene(light.clone()), scene(with_shadows(light.clone())));
    // The shadow goes from -1 to 1 across and from 1 to 3 up.
    for (x, y) in [(0.0, 2.0), (-0.8, 2.0), (0.8, 2.0), (0.0, 2.8), (-0.8, 1.2)] {
        assert!(at(&without, x, y)[0] > 60, "{x} {y}");
        assert_eq!(at(&with, x, y), [0; 3], "{x} {y}");
    }
    for (x, y) in [(-1.3, 2.0), (1.3, 2.0), (0.0, 3.3), (0.0, 0.3), (0.0, -2.0)] {
        assert_eq!(at(&with, x, y), at(&without, x, y), "{x} {y}");
    }
    // The box of its entity, such as the glass of a lantern, lets the light out.
    let mut inside = with_shadows(light);
    inside.item.position = [0.0, 1.0, 2.0];
    inside.item.size = [1.0, 1.0, 0.1];
    assert!(at(&scene(inside), 0.0, 1.8)[0] > 90);
}

#[test]
fn a_lamp_does_not_make_a_surface_shade_itself_nor_show_the_sides_of_its_maps() {
    // Five sides of the maps see the wall, the last ones at a very small angle.
    let light = |x: f32| lamp([x, 0.3, 0.7], [0.3; 3], 9.0);
    for count in [1_u8, 5] {
        let lamps: Vec<_> = (0..count).map(|it| light(f32::from(it) - 2.0)).collect();
        let without = draw(&wall(lamps.clone()));
        let with = draw(&wall(lamps.into_iter().map(with_shadows).collect()));
        let differ = with.rgba.iter().zip(&without.rgba).filter(|(a, b)| a.abs_diff(**b) > 1);
        assert_eq!(differ.count(), 0, "{count}");
    }
}

#[test]
fn a_shadow_falls_to_every_side_of_a_lamp() {
    // A lamp inside a room of balls: each is in the way of the wall behind it.
    let sides = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let sides = sides.into_iter().flat_map(|it| [it, it.map(|metres| -metres)]);
    for side in sides {
        let far = side.map(|metres| metres * 3.0);
        let target = side.map(|metres| metres * 2.4);
        let projection = Projection::Orthographic { height: 1.0 };
        // Looks at the wall across its side, from just behind the ball.
        let aside = [side[1], side[2], side[0]];
        let position = [0, 1, 2].map(|it| side[it] * 1.5 + aside[it] * 1.5);
        let camera = Camera { position, target, projection };
        let sun = Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() };
        let middle = |lamps| {
            let items = vec![thing(far, [1.2; 3]), thing(side, [0.4; 3])];
            let image = draw(&Frame {
                items,
                sun: sun.clone(),
                lamps,
                ..Frame::new(camera.clone(), [0.0; 3])
            });
            image.rgba[((100 * SIDE + 100) * 4) as usize]
        };
        let light = lamp([0.0; 3], [9.0; 3], 9.0);
        assert!(middle(vec![light.clone()]) > 90, "{side:?}");
        assert_eq!(middle(vec![with_shadows(light)]), 0, "{side:?}");
    }
}

#[test]
fn pictures_one_after_another_are_the_same_as_each_alone() {
    // Shadows of a picture may stay for the next one. The sun lights it too.
    let scene = |lamps: &[f32], x: f32| {
        let lamps = lamps.iter().map(|x| with_shadows(lamp([*x, 0.0, 2.0], [2.0; 3], 9.0)));
        let mut frame = wall(lamps.collect());
        frame.sun = Sun { direction: [1.0, 0.0, -1.0], color: [0.2; 3], ..Sun::default() };
        frame.items.push(thing([x, 0.0, 1.0], [0.5; 3]));
        let ball = Item { shape: Shape::Ball, ..thing([-x, 2.0, 1.0], [0.5; 3]) };
        frame.items.push(ball);
        frame
    };
    let mut bigger = scene(&[-3.0, 3.0], 1.0);
    bigger.items[1].size = [1.0; 3];
    let mut without = scene(&[-3.0, 3.0], 1.0);
    without.items.truncate(1);
    let pictures = [
        scene(&[-3.0, 3.0], 1.0),
        scene(&[-3.0, 3.0], 1.0),
        // The second lamp leaves while everything of the first one changes, and then comes back.
        scene(&[0.0], 1.0),
        scene(&[-3.0, 3.0], 1.0),
        scene(&[-3.0, 3.0], 1.5),
        bigger,
        without,
        // Five lamps have smaller maps.
        scene(&[-3.0, 3.0, 0.0, 1.0, 2.0], 1.0),
        scene(&[-3.0, 3.0], 1.0),
        wall(Vec::new()),
        scene(&[-3.0, 3.0], 1.0),
    ];
    let renderer = Renderer::new().unwrap();
    for (place, frame) in pictures.iter().enumerate() {
        let after_others = renderer.render(frame, SIDE, SIDE).unwrap();
        assert!(after_others == draw(frame), "picture {place}");
    }
}
