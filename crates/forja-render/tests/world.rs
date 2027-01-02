//! The light that bounces around the camera. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_assets::{Material, Mesh, Model, Vertex};
use forja_render::{Art, Frame, Image, Item, PlacedLamp, PlacedModel, Renderer};
use forja_schema::{Camera, Fog, Lamp, Look, Projection, Shape, Sky, Sun};
use glam::{Quat, Vec3};

const SIDE: u32 = 64;
const EVEN: Sky = Sky { top: [0.5; 3], horizon: [0.5; 3], ground: [0.5; 3] };

fn thing(position: Vec3, size: Vec3, color: [f32; 3]) -> Item {
    let (position, rotation) = (position.into(), Quat::IDENTITY.to_array());
    Item { id: 0, shape: Shape::Box, position, rotation, size: size.into(), color }
}

/// Without the shade of contact, which would hide what these tests look for.
fn frame(eye: Vec3, target: Vec3, items: Vec<Item>) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let camera = Camera { position: eye.into(), target: target.into(), projection };
    let look = Some(Look { bounced_light: true, contact_shade: false, ..Look::default() });
    let sun = Sun { color: [0.0; 3], ambient: [0.0; 3], shadows: true, ..Sun::default() };
    Frame { items, look, sun, ..Frame::new(camera, [0.0; 3]) }
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

/// The mean red, green and blue around a place, from 0 to 1 to the right and down.
fn color(image: &Image, right: f32, down: f32) -> [f32; 3] {
    let [x, y] = [right, down].map(|it| (it * SIDE as f32) as usize);
    let places =
        (y - 2..y + 2).flat_map(|y| (x - 2..x + 2).map(move |x| (y * SIDE as usize + x) * 4));
    let sum = places.fold([0.0; 3], |sum, start| {
        [0, 1, 2].map(|it| sum[it] + f32::from(image.rgba[start + it]) / 16.0)
    });
    sum.map(|it| it.round())
}

/// A house of 8 metres without its front, towards `+Z`, on a large floor.
fn house(wall: f32) -> Vec<Item> {
    let side = |place: Vec3, size: Vec3| thing(place, size, [0.8; 3]);
    vec![
        side(Vec3::new(0.0, -0.5, 0.0), Vec3::new(300.0, 1.0, 300.0)),
        side(Vec3::new(-4.0, 2.0, 0.0), Vec3::new(wall, 4.0, 8.0)),
        side(Vec3::new(4.0, 2.0, 0.0), Vec3::new(wall, 4.0, 8.0)),
        side(Vec3::new(0.0, 2.0, -4.0), Vec3::new(8.0, 4.0, wall)),
        side(Vec3::new(0.0, 4.0, 0.0), Vec3::new(8.0 + wall, wall, 8.0 + wall)),
    ]
}

/// The same with its front.
fn closed(wall: f32) -> Vec<Item> {
    let front = thing(Vec3::new(0.0, 2.0, 4.0), Vec3::new(8.0, 4.0, wall), [0.8; 3]);
    house(wall).into_iter().chain([front]).collect()
}

#[test]
fn a_thing_alone_under_an_even_sky_has_its_light() {
    let mut frame = frame(Vec3::new(3.0, 2.0, 4.0), Vec3::ZERO, Vec::new());
    frame.sky = Some(EVEN);
    frame.items = vec![thing(Vec3::ZERO, Vec3::ONE, [1.0; 3])];
    let with = draw(&frame);
    frame.look.as_mut().unwrap().bounced_light = false;
    let without = draw(&frame);
    let most = with.rgba.iter().zip(&without.rgba).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(most <= Some(6), "{most:?}");
}

#[test]
fn the_sky_and_the_sun_do_not_enter_a_closed_house_even_through_thin_walls() {
    for wall in [0.5, 0.1] {
        let inside = Vec3::new(1.0, 2.0, 2.0);
        let mut frame = frame(inside, Vec3::new(-1.0, 1.0, -4.0), closed(wall));
        frame.sky = Some(EVEN);
        frame.sun.color = [3.0; 3];
        frame.sun.direction = [0.5, 1.0, 0.3];
        let image = draw(&frame);
        let lit = image.rgba.chunks(4).filter(|it| it[0] > 40).count();
        // Thinner than the cells, some light comes through where two of them meet (E85).
        let most = if wall < 0.25 { image.rgba.len() / 4 / 25 } else { 4 };
        assert!(lit <= most, "{wall}: {lit}");
    }
}

#[test]
fn light_enters_a_house_and_is_less_far_from_the_door() {
    let mut frame = frame(Vec3::new(0.0, 2.0, 3.5), Vec3::new(-4.0, 1.5, -1.0), house(0.3));
    frame.sky = Some(EVEN);
    let image = draw(&frame);
    let [near, far] = [0.1, 0.9].map(|x| color(&image, x, 0.5)[1]);
    assert!(near > far + 10.0 && far > 20.0, "{near} {far}");
}

#[test]
fn the_ground_in_the_sun_lights_a_wall_with_its_colour() {
    let ground = thing(Vec3::new(0.0, -0.5, 0.0), Vec3::new(60.0, 1.0, 60.0), [0.9, 0.1, 0.1]);
    let wall = thing(Vec3::new(0.0, 3.0, 0.0), Vec3::new(8.0, 6.0, 1.0), [0.8; 3]);
    let mut frame = frame(Vec3::new(0.0, 3.0, 9.0), Vec3::new(0.0, 3.0, 0.0), vec![ground, wall]);
    // From behind the ground in front of the wall, which itself is not lit.
    frame.sun.direction = [1.0, 1.0, -0.01];
    frame.sun.color = [3.0; 3];
    let image = draw(&frame);
    let [red, green, _] = color(&image, 0.5, 0.45);
    assert!(red > 60.0 && green < red * 0.6, "{red} {green}");
}

/// Fog reads the probes that light no surface, which send fewer rays, and those beside one inside a
/// thing.
#[test]
fn the_air_is_lit_evenly_far_from_things_and_near_them() {
    let mut frame = frame(Vec3::new(0.0, 3.0, 14.0), Vec3::new(0.0, 5.0, 0.0), house(0.3));
    let cube = |index: f32| {
        let place =
            Vec3::new(index * 1.7 - 7.0, 5.0 + (index * 2.3) % 4.0, 3.0 + index * 1.3 % 5.0);
        thing(place, Vec3::splat(0.1 + 0.1 * index), [0.5; 3])
    };
    frame.items.extend((0..9_u8).map(|index| cube(index.into())));
    frame.sky = Some(EVEN);
    frame.fog = Some(Fog { visibility: 10.0, color: None, height: None, lit: true });
    let image = draw(&frame);
    let reds = [0.1, 0.3, 0.5, 0.7, 0.9].map(|right| color(&image, right, 0.05)[0]);
    assert!(reds.iter().all(|red| (red - 168.0).abs() < 8.0), "{reds:?}");
}

#[test]
fn a_lamp_lights_what_it_does_not_see() {
    let mut frame = frame(Vec3::new(0.0, 2.0, 3.0), Vec3::new(3.0, 1.0, -3.0), closed(0.3));
    // Between the lamp and the wall that is seen.
    frame.items.push(thing(Vec3::new(0.0, 1.5, -2.0), Vec3::new(0.3, 3.0, 4.0), [0.8, 0.2, 0.2]));
    let lamp = Lamp { color: [20.0; 3], reach: 12.0, shadows: true, ..Lamp::default() };
    let item = thing(Vec3::new(-2.0, 1.0, -2.5), Vec3::splat(0.1), [1.0; 3]);
    frame.lamps = vec![PlacedLamp { lamp, item }];
    let hidden = color(&draw(&frame), 0.6, 0.6);
    assert!(hidden[0] > 12.0, "{hidden:?}");
    frame.look.as_mut().unwrap().bounced_light = false;
    assert_eq!(color(&draw(&frame), 0.6, 0.6), [0.0; 3]);
}

#[test]
fn pictures_one_after_another_have_the_same_light_as_each_alone() {
    let mut start = frame(Vec3::new(0.0, 2.0, 3.0), Vec3::new(-3.0, 1.0, -4.0), house(0.3));
    start.sky = Some(EVEN);
    let mut moved = start.clone();
    moved.camera.position = [0.6, 2.0, 5.0];
    let mut changed = moved.clone();
    changed.items.insert(1, thing(Vec3::new(-2.0, 1.0, -2.0), Vec3::ONE, [0.9, 0.0, 0.0]));
    // Only the smaller boxes have this one, so the larger ones keep their light.
    let mut small = changed.clone();
    small.items.push(thing(Vec3::new(-2.0, 2.5, -2.0), Vec3::splat(0.4), [0.0, 0.0, 0.9]));
    small.camera.position = [0.6, 2.0, 4.0];
    let mut darker = small.clone();
    darker.sky = Some(Sky { top: [0.1; 3], ..EVEN });
    let renderer = Renderer::new().unwrap();
    let frames = [&start, &start, &moved, &changed, &small, &darker, &start];
    for (place, frame) in frames.iter().enumerate() {
        assert!(renderer.render(frame, SIDE, SIDE).unwrap() == draw(frame), "picture {place}");
    }
}

#[test]
fn rays_that_nothing_crossed_are_kept_and_the_light_is_the_same() {
    let mut frame = frame(Vec3::new(0.0, 2.0, 3.0), Vec3::new(-3.0, 1.0, -4.0), house(0.3));
    frame.sky = Some(EVEN);
    let item = thing(Vec3::new(3.0, 2.0, 0.0), Vec3::splat(0.1), [1.0; 3]);
    let lamp = Lamp { color: [2.0; 3], reach: 9.0, ..Lamp::default() };
    frame.lamps = vec![PlacedLamp { lamp, item }];
    let renderer = Renderer::new().unwrap();
    let same = |frame: &Frame, what: &str| {
        assert!(renderer.render(frame, SIDE, SIDE).unwrap() == draw(frame), "{what}");
    };
    same(&frame, "the first one");
    for step in 0..4_u8 {
        let place = Vec3::new(f32::from(step) * 1.3 - 3.0, 1.0, -2.0);
        frame.items.truncate(5);
        frame.items.push(thing(place, Vec3::new(0.6, 1.8, 0.6), [0.9, 0.1, 0.1]));
        same(&frame, "something goes through the room");
    }
    frame.lamps[0].lamp.color = [0.5, 1.0, 2.0];
    same(&frame, "only the lamp changes");
    frame.items.truncate(5);
    same(&frame, "it leaves");
}

#[test]
fn the_light_goes_little_by_little_to_the_one_of_a_picture_alone() {
    let mut start = frame(Vec3::new(0.0, 2.0, 3.0), Vec3::new(-3.0, 1.0, -4.0), house(0.3));
    start.sky = Some(EVEN);
    start.tick_seconds = 1.0 / 60.0;
    let mut darker = start.clone();
    darker.sky = Some(Sky { top: [0.1; 3], horizon: [0.1; 3], ground: [0.1; 3] });
    let mut other = start.clone();
    other.camera.position = [0.6, 2.0, 5.0];
    other.items.insert(1, thing(Vec3::new(-2.0, 1.0, -2.0), Vec3::ONE, [0.9, 0.0, 0.0]));
    let renderer = Renderer::new().unwrap();
    let mut tick = 0;
    let mut next = |frame: &Frame, ticks: u64| {
        tick += ticks;
        renderer.render_next(&Frame { tick, ..frame.clone() }, SIDE, SIDE).unwrap()
    };
    let bright = |image: &Image| color(image, 0.2, 0.5)[1];
    assert!(next(&start, 1) == draw(&start), "the first one has all its light");
    let mut last = bright(&draw(&start));
    let end = bright(&draw(&darker));
    let mut steps = Vec::new();
    for _ in 0..20 {
        let now = bright(&next(&darker, 1));
        steps.push(last - now);
        last = now;
    }
    // One third of a second is enough, and no picture has much more of the change than others.
    let most = steps.iter().copied().fold(0.0, f32::max);
    assert!(
        steps.iter().all(|it| *it >= -1.0) && most < steps.iter().sum::<f32>() / 4.0,
        "{steps:?}"
    );
    assert_eq!(last, end);
    assert!(next(&darker, 1) == draw(&darker), "it ends as alone");
    // Several changes, one on top of the other, with pictures of any length.
    for (frame, ticks) in [(&other, 1), (&start, 4), (&darker, 2), (&other, 3), (&start, 0)] {
        next(frame, ticks);
        next(frame, ticks);
    }
    for _ in 0..30 {
        next(&other, 1);
    }
    assert!(next(&other, 1) == draw(&other), "it ends as alone after all of them");
    let mut away = start.clone();
    away.items.push(thing(Vec3::new(900.0, 1.0, 0.0), Vec3::ONE, [0.0, 0.9, 0.0]));
    away.camera.position = [900.0, 2.0, 5.0];
    away.camera.target = [900.0, 1.0, 0.0];
    assert!(next(&away, 1) == draw(&away), "another place has all its light at once");
}

#[test]
fn the_light_does_not_jump_when_the_camera_walks() {
    // Lamps between a wall and the ground, whose light larger cells know worse.
    let wall = thing(Vec3::new(0.0, 5.0, -5.0), Vec3::new(200.0, 10.0, 1.0), [0.8; 3]);
    let ground = thing(Vec3::new(0.0, -0.5, 0.0), Vec3::new(200.0, 1.0, 200.0), [0.8; 3]);
    let lamps = (0..20_u8).map(|index| {
        let place = Vec3::new(f32::from(index) * 2.0 - 10.0, 0.4, -4.1);
        let lamp = Lamp { color: [2.0; 3], reach: 6.0, ..Lamp::default() };
        PlacedLamp { lamp, item: thing(place, Vec3::splat(0.05), [1.0; 3]) }
    });
    let lamps: Vec<_> = lamps.collect();
    let at = |right: f32| {
        let eye = Vec3::new(right, 2.0, 0.0);
        let mut frame = frame(eye, eye + Vec3::new(9.0, 0.0, -4.5), vec![wall, ground]);
        frame.lamps = lamps.clone();
        draw(&frame)
    };
    // The smallest box goes one probe to the right at half a metre, the second at one metre, and so on.
    for place in [0.5, 1.0, 2.0, 4.0] {
        let [last, next] = [-0.001, 0.001].map(|step| at(place + step));
        let places = (1..16_u8).flat_map(|y| (1..16_u8).map(move |x| (x, y)));
        let jumps = places.map(|(x, y)| {
            let [last, next] =
                [&last, &next].map(|it| color(it, f32::from(x) / 16.0, f32::from(y) / 16.0)[0]);
            (last - next).abs()
        });
        let most = jumps.fold(0.0, f32::max);
        assert!(most <= 4.0, "{place}: {most}");
    }
}

/// A cube of one metre that gives light.
fn cube(emissive: [f32; 3], looks: Vec<Look>) -> Renderer {
    cube_of(Material { emissive, ..Material::default() }, looks)
}

/// A cube of one metre, whose sides look outwards.
fn cube_of(material: Material, looks: Vec<Look>) -> Renderer {
    let mut mesh = Mesh { material, ..Mesh::default() };
    for normal in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
        let across = normal.any_orthonormal_vector();
        let up = normal.cross(across);
        let first = mesh.vertices.len() as u32;
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            mesh.vertices.push(Vertex {
                position: (normal + across * x + up * y) / 2.0,
                normal,
                uv: [0.0; 2],
                color: [u16::MAX; 4],
                bones: [0; 4],
                weights: [0; 4],
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|it| first + it));
    }
    let bounds = [Vec3::splat(-0.5), Vec3::splat(0.5)];
    let model =
        Model { meshes: vec![mesh], textures: Vec::new(), rig: None, bounds, ignored: Vec::new() };
    let mut renderer = Renderer::new().unwrap();
    let models = [("cube".to_string(), model)].into();
    renderer.load(&Art { models, looks, ..Art::default() }).unwrap();
    renderer
}

fn placed(item: Item) -> PlacedModel {
    let model = "cube".to_string();
    PlacedModel { model, coat: None, animation: None, expression: BTreeMap::new(), item }
}

#[test]
fn a_model_stops_the_light_as_its_shape_does_and_gives_its_own() {
    let floor = thing(Vec3::new(0.0, -0.5, 0.0), Vec3::new(60.0, 1.0, 60.0), [0.8; 3]);
    let block = thing(Vec3::new(0.0, 2.0, 0.0), Vec3::splat(4.0), [1.0; 3]);
    let mut shape = frame(Vec3::new(5.0, 3.0, 7.0), Vec3::new(1.5, 0.0, 2.5), vec![floor, block]);
    shape.sky = Some(EVEN);
    let mut model = shape.clone();
    let item = model.items.pop().unwrap();
    model.models = vec![placed(item)];
    // On the floor, beside the block and far from it.
    let floor_of = |image: &Image| [0.5, 0.9].map(|down| color(image, 0.5, down)[1]);
    let bounces = vec![Look { bounced_light: true, ..Look::default() }];
    let renderer = cube([0.0; 3], bounces.clone());
    let shape = floor_of(&renderer.render(&shape, SIDE, SIDE).unwrap());
    let dark = floor_of(&renderer.render(&model, SIDE, SIDE).unwrap());
    assert!(shape[1] > shape[0] + 10.0, "{shape:?}");
    assert!((0..2).all(|it| (shape[it] - dark[it]).abs() < 8.0), "{shape:?} {dark:?}");
    // Nothing is prepared for a level that does not say that it may have this light.
    let unready = cube([0.0; 3], vec![Look::default()]);
    let unready = floor_of(&unready.render(&model, SIDE, SIDE).unwrap());
    assert!(unready[0] > dark[0] + 10.0, "{unready:?} {dark:?}");
    model.sky = None;
    let image = cube([0.0, 1.0, 0.0], bounces).render(&model, SIDE, SIDE).unwrap();
    let [red, green, _] = color(&image, 0.5, 0.5);
    assert!(red < green / 4.0 && green > 60.0, "{red} {green}");
}

#[test]
fn metal_reflects_an_even_sky_in_the_open_and_not_inside_a_closed_house() {
    let bounces = Look { bounced_light: true, contact_shade: false, ..Look::default() };
    for roughness in [0.1, 0.5, 1.0] {
        let metal = Material { metallic: 1.0, roughness, ..Material::default() };
        let renderer = cube_of(metal, vec![bounces.clone()]);
        let middle =
            |frame: &Frame| color(&renderer.render(frame, SIDE, SIDE).unwrap(), 0.5, 0.5)[1];
        let place = Vec3::new(0.0, 1.5, 0.0);
        let mut open = frame(Vec3::new(1.5, 2.5, 2.5), place, Vec::new());
        open.sky = Some(EVEN);
        open.models = vec![placed(thing(place, Vec3::ONE, [1.0; 3]))];
        let mut inside = open.clone();
        inside.items = closed(0.5);
        let mut alone = open.clone();
        alone.look = Some(Look { bounced_light: false, ..bounces.clone() });
        let [open, inside, alone] = [&open, &inside, &alone].map(middle);
        assert!((open - alone).abs() <= 6.0, "{roughness}: {open} {alone}");
        assert!(alone > 100.0 && inside < 40.0, "{roughness}: {inside} {alone}");
    }
}

#[test]
fn the_light_goes_evenly_along_a_model_that_crosses_many_probes() {
    for metallic in [0.0, 1.0] {
        let material = Material { metallic, ..Material::default() };
        let renderer = cube_of(material, vec![Look { bounced_light: true, ..Look::default() }]);
        // A side of 3.6 metres, in the shade of a house whose walls have other colours.
        let mut frame = frame(Vec3::new(0.0, 2.0, 3.9), Vec3::new(0.0, 2.0, 0.0), house(0.5));
        frame.items[1].color = [0.9, 0.1, 0.1];
        frame.items[2].color = [0.1, 0.9, 0.1];
        frame.sky = Some(EVEN);
        // Behind the side, so that it only gets what bounces.
        let lamp = Lamp { color: [30.0; 3], reach: 3.0, ..Lamp::default() };
        let item = thing(Vec3::new(-3.0, 2.0, 0.7), Vec3::splat(0.05), [1.0; 3]);
        frame.lamps = vec![PlacedLamp { lamp, item }];
        let block = thing(Vec3::new(0.0, 2.0, -1.0), Vec3::splat(3.6), [1.0; 3]);
        frame.models = vec![placed(block)];
        let image = renderer.render(&frame, SIDE, SIDE).unwrap();
        for channel in 0..2 {
            let row: Vec<_> = (6..58_u8)
                .map(|x| color(&image, f32::from(x) / SIDE as f32, 0.4)[channel])
                .collect();
            let most = row.windows(2).map(|it| (it[0] - it[1]).abs()).fold(0.0, f32::max);
            let whole = row[0] - row[row.len() - 1];
            assert!(whole > 30.0 && most <= whole / 15.0, "{metallic} {channel}: {most} {whole}");
        }
    }
}
