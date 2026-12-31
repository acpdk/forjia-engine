//! The light of each source apart, which joined must be the one of the whole scene.
#![allow(clippy::arithmetic_side_effects, clippy::disallowed_methods, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::f32::consts::PI;

use forja_judge::{Judge, Source, Zones};
use forja_render::{Frame, Item, PlacedLamp};
use forja_schema::{Camera, Lamp, Projection, Shape, Sky, Sun};
use glam::{Quat, Vec3};

fn thing(position: Vec3, size: Vec3, color: [f32; 3]) -> Item {
    let (position, rotation) = (position.into(), Quat::IDENTITY.to_array());
    Item { id: 0, shape: Shape::Box, position, rotation, size: size.into(), color }
}

fn lamp(position: Vec3, color: [f32; 3]) -> PlacedLamp {
    let lamp = Lamp { color, reach: 1000.0, shadows: true, ..Lamp::default() };
    PlacedLamp { lamp, item: thing(position, Vec3::splat(0.1), [1.0; 3]) }
}

fn frame(sun: Sun, items: Vec<Item>) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let camera = Camera { position: [0.0, 1.0, 0.0], target: [0.0, 1.0, 1.0], projection };
    Frame { sun, items, ..Frame::new(camera, [0.0; 3]) }
}

/// The inside of a cube of 2 metres around the origin.
fn walls(share: f32) -> Vec<Item> {
    let sides = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
    let wall = |side: Vec3| thing(side * 2.0, Vec3::splat(6.0) - side.abs() * 4.0, [share; 3]);
    sides.map(wall).into()
}

/// Places along each side of the wall of [`walls`] towards z.
const COUNT: u32 = 16;

fn on_grid(index: u32) -> Vec3 {
    let at = |it: u32| (it as f32 + 0.5) / COUNT as f32 * 2.0 - 1.0;
    Vec3::new(at(index % COUNT), at(index / COUNT), 1.0)
}

/// The mean of what arrives at the wall of [`walls`] towards z, and how far a place is from its
/// neighbours, as a part of it.
fn on_wall(arriving: impl Fn(Vec3, u64) -> f32) -> (f32, f32) {
    let count = 16;
    let at = |it: u32| (it as f32 + 0.5) / count as f32 * 2.0 - 1.0;
    let place = |index: u32| Vec3::new(at(index % count), at(index / count), 1.0);
    let found: Vec<f32> = (0..count * count).map(|it| arriving(place(it), u64::from(it))).collect();
    let mean = found.iter().sum::<f32>() / found.len() as f32;
    let steps = found.iter().zip(&found[1..]).map(|(a, b)| (a - b).abs());
    (mean, steps.sum::<f32>() / (found.len() - 1) as f32 / mean)
}

fn near(found: f32, right: f32, part: f32) {
    assert!((found / right - 1.0).abs() < part, "{found} is not {right}");
}

#[test]
fn the_sources_with_their_colours_are_all_the_light() {
    let sun = Sun { direction: [0.4, 0.8, -0.3], color: [3.0, 2.0, 1.0], ..Sun::default() };
    let floor = thing(Vec3::new(0.0, -0.5, 0.0), Vec3::new(20.0, 1.0, 20.0), [0.6, 0.5, 0.4]);
    let wall = thing(Vec3::new(0.0, 1.0, 1.5), Vec3::new(4.0, 2.0, 0.2), [0.8, 0.2, 0.1]);
    let mut frame = frame(sun, vec![floor, wall]);
    frame.sky = Some(Sky { top: [0.2, 0.4, 0.9], horizon: [0.8; 3], ground: [0.3; 3] });
    frame.lamps = vec![lamp(Vec3::new(1.0, 1.0, 0.0), [0.0, 2.0, 0.0])];
    let models = BTreeMap::new();
    let judge = Judge::new(&frame, &models);
    let sources = Source::all(&frame, &[frame.sun.direction]);
    assert_eq!(sources.len(), 6);
    let (place, normal) = (Vec3::new(0.3, 0.0, 0.8), Vec3::Y);
    let each = judge.arriving_each((place, normal), (&sources, None), 40_000, 1);
    let joined: Vec3 = sources.iter().zip(&each).map(|(it, light)| it.color(&frame) * light).sum();
    let right = judge.arriving(place, normal, 40_000, 2);
    for channel in 0..3 {
        near(joined[channel], right[channel], 0.02);
    }
}

#[test]
fn a_source_that_is_off_or_elsewhere_keeps_its_light_apart() {
    let sun = Sun { shadows: true, ..Sun::default() };
    let mut frame = frame(sun, walls(0.5));
    frame.lamps = vec![lamp(Vec3::ZERO, [0.0; 3]), lamp(Vec3::splat(50.0), [9.0; 3])];
    let models = BTreeMap::new();
    let judge = Judge::new(&frame, &models);
    let sources = [Source::Lamp(0), Source::Lamp(1), Source::Sun([0.0, 1.0, 0.0])];
    let place = (Vec3::new(0.2, 0.1, 1.0), Vec3::NEG_Z);
    let each = judge.arriving_each(place, (&sources, None), 500, 1);
    // One is off but would light the room, and what is outside does not get in.
    assert!(each[0].x > 0.1, "{each:?}");
    assert_eq!(each[1..], [Vec3::ZERO; 2]);
}

#[test]
fn zones_know_all_the_bounces() {
    let share = 0.8;
    let mut frame = frame(Sun::default(), walls(share));
    frame.lamps = vec![lamp(Vec3::ZERO, [1.0; 3])];
    let (mean, _) = with_and_without_zones(&frame)[0];
    // As in `a_closed_room_of_shapes_has_the_light_of_all_its_bounces`.
    near(mean, 4.0 * PI / 24.0 * share / (1.0 - share), 0.03);
}

#[test]
fn zones_have_little_noise_where_light_gets_in_through_a_slit() {
    let mut walls = walls(0.8);
    walls[5].position = [-1.05, 0.0, -2.0];
    walls[5].size = [3.9, 6.0, 2.0];
    let mut frame = frame(Sun::default(), walls);
    frame.lamps = vec![lamp(Vec3::new(0.95, 0.0, -1.5), [1.0; 3])];
    let [(mean, noise), (right, noise_without)] = with_and_without_zones(&frame);
    // The whole paths have a noise of 4 % in their mean.
    near(mean, right, 0.1);
    assert!(noise < noise_without / 2.0, "{noise} {noise_without}");
}

/// What [`on_wall`] says of the first lamp with few paths that end at zones, and with whole ones.
fn with_and_without_zones(frame: &Frame) -> [(f32, f32); 2] {
    let models = BTreeMap::new();
    let judge = Judge::new(frame, &models);
    let sources = [Source::Lamp(0)];
    let seen: Vec<_> = (0..COUNT * COUNT).map(|it| (on_grid(it), Vec3::NEG_Z)).collect();
    let zones = Zones::new(&judge, &sources, (&[Vec3::ZERO], &seen), 0.125);
    [Some(&zones), None].map(|zones| {
        on_wall(|place, seed| {
            judge.arriving_each((place, Vec3::NEG_Z), (&sources, zones), 1000, seed)[0].x
        })
    })
}
