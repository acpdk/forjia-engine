//! The light computed before the game is played, read as the engine reads it.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::disallowed_methods,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use std::collections::BTreeMap;

use forja_judge::{Judge, Source};
use forja_render::{Frame, Item, PlacedLamp, PreparedLight, unpack_light};
use forja_schema::{Camera, Lamp, Projection, Shape, Sky, Sun};
use glam::{IVec3, Quat, Vec3, Vec4};

const RED: [f32; 3] = [0.8, 0.1, 0.1];
const GREY: [f32; 3] = [0.6; 3];

fn thing(id: u64, position: [f32; 3], size: [f32; 3], color: [f32; 3]) -> Item {
    Item { id, shape: Shape::Box, position, rotation: Quat::IDENTITY.to_array(), size, color }
}

/// A room of 4 by 3 by 4 metres with a window towards x, a red wall and a lamp, under the sky.
fn room() -> Frame {
    let projection = Projection::Perspective { fov_degrees: 70.0 };
    let camera = Camera { position: [0.0, 1.6, 1.5], target: [0.0, 1.0, -2.0], projection };
    let sun = Sun { direction: [0.8, 0.6, 0.0], color: [6.0; 3], shadows: true, ..Sun::default() };
    let lamp = Lamp { color: [0.0, 1.0, 0.0], reach: 8.0, shadows: true, ..Lamp::default() };
    let item = thing(9, [-1.0, 2.0, -1.0], [0.05; 3], [1.0; 3]);
    Frame {
        sun,
        sky: Some(Sky { top: [0.5, 0.8, 1.6], horizon: [1.2; 3], ground: [0.3; 3] }),
        items: vec![
            thing(1, [0.0, -0.1, 0.0], [4.4, 0.2, 4.4], GREY),
            thing(2, [0.0, 3.1, 0.0], [4.4, 0.2, 4.4], GREY),
            thing(3, [-2.1, 1.5, 0.0], [0.2, 3.0, 4.4], RED),
            thing(4, [0.0, 1.5, 2.1], [4.4, 3.0, 0.2], GREY),
            thing(5, [0.0, 1.5, -2.1], [4.4, 3.0, 0.2], GREY),
            // The wall of the window, which goes from 1 to 2 metres high.
            thing(6, [2.1, 0.5, 0.0], [0.2, 1.0, 4.4], GREY),
            thing(7, [2.1, 2.5, 0.0], [0.2, 1.0, 4.4], GREY),
        ],
        lamps: vec![PlacedLamp { lamp, item }],
        ..Frame::new(camera, [0.0; 3])
    }
}

/// Reads the light of a source in each place, as `around.wgsl` does with that of all.
struct Reader<'a> {
    light: &'a PreparedLight,
    /// The numbers of each place.
    all: Vec<[Vec4; 3]>,
}

impl<'a> Reader<'a> {
    fn new(light: &'a PreparedLight, colors: &[Vec3]) -> Self {
        let mut all = vec![[Vec4::ZERO; 3]; light.places as usize];
        for (source, color) in light.sources.iter().zip(colors) {
            for (place, packed) in source.places.iter().zip(&source.light) {
                let found = unpack_light(*packed);
                for channel in 0..3 {
                    all[*place as usize][channel] += found[channel] * color[channel];
                }
            }
        }
        Self { light, all }
    }

    fn arriving(&self, place: Vec3, normal: Vec3) -> Vec3 {
        let levels = self.light.levels.iter().enumerate().rev();
        let read = levels.filter_map(|(level, cubes)| {
            let at = place / self.light.coarsest * (1 << level) as f32 + normal * 0.3;
            let cube = (at / 4.0).floor();
            let (_, index) = cubes.iter().find(|it| it.0 == cube.as_ivec3().to_array())?;
            Some((*index as usize, at - cube * 4.0))
        });
        let (cube, inside) = { read }.next().unwrap();
        let first = inside.floor().min(Vec3::splat(3.0));
        let mut sum = Vec3::ZERO;
        for corner in 0..8 {
            let step = IVec3::new(corner & 1, corner >> 1 & 1, corner >> 2);
            let share = Vec3::select(step.cmpeq(IVec3::ONE), inside - first, 1.0 + first - inside);
            let at = first.as_ivec3() + step;
            let index = self.light.cubes[cube][(at.x + at.y * 5 + at.z * 25) as usize];
            let light = self.all[index as usize].map(|it| it.dot(normal.extend(1.0)));
            sum += Vec3::from(light) * share.element_product();
        }
        sum
    }
}

/// Places of the floor, the ceiling and three walls, away from the corners.
fn places() -> Vec<(Vec3, Vec3)> {
    let mut all = Vec::new();
    for a in [-1.5, -0.5, 0.5, 1.5] {
        for b in [-1.2, 0.1, 1.3] {
            let high = 1.5 + b * 0.8;
            all.push((Vec3::new(a, 0.0, b), Vec3::Y));
            all.push((Vec3::new(a, 3.0, b), Vec3::NEG_Y));
            all.push((Vec3::new(-2.0, high, a), Vec3::X));
            all.push((Vec3::new(a, high, -2.0), Vec3::Z));
            all.push((Vec3::new(a, high, 2.0), Vec3::NEG_Z));
        }
    }
    all
}

#[test]
fn the_light_of_a_room_is_right_also_when_its_sources_change() {
    let mut frame = room();
    let models = BTreeMap::new();
    let light = {
        let judge = Judge::new(&frame, &models);
        judge.prepare(&[frame.camera.clone()], &[frame.sun.direction], &[])
    };
    let light = PreparedLight::from_bytes(&light.to_bytes()).unwrap();
    assert_eq!(light.things.len(), 7);
    assert!(light.cubes.len() <= 2500);
    let sources = Source::all(&frame, &[frame.sun.direction]);
    let off = |frame: &Frame| {
        let colors: Vec<Vec3> = sources.iter().map(|it| it.color(frame)).collect();
        let reader = Reader::new(&light, &colors);
        let judge = Judge::new(frame, &models);
        let one = |(place, normal): (Vec3, Vec3)| {
            let right = judge.arriving(place, normal, 20_000, 7);
            (reader.arriving(place, normal) - right).abs().element_sum() / right.element_sum()
        };
        let all: Vec<f32> = places().into_iter().map(one).collect();
        all.iter().sum::<f32>() / all.len() as f32
    };
    let before = off(&frame);
    assert!(before < 0.08, "{before}");
    // The sun and the lamp are switched off and the sky changes, and nothing is computed again.
    frame.sun.color = [0.0; 3];
    frame.lamps[0].lamp.color = [0.0; 3];
    frame.sky = Some(Sky { top: [0.1; 3], horizon: [2.0, 0.5, 0.1], ground: [0.2; 3] });
    let after = off(&frame);
    assert!(after < 0.08, "{after}");
}

#[test]
fn what_opens_leaves_the_right_light_shut_open_and_when_it_is_computed_for_both() {
    let with_shutter = |z: f32| {
        let mut frame = room();
        frame.items.push(thing(10, [2.1, 1.5, z], [0.2, 1.0, 4.4], GREY));
        frame
    };
    let (shut, open) = (with_shutter(0.0), with_shutter(4.4));
    let models = BTreeMap::new();
    let pose = *Judge::things(&open).iter().find(|it| it.id == 10).unwrap();
    let light = Judge::new(&shut, &models).prepare(
        std::slice::from_ref(&shut.camera),
        &[shut.sun.direction],
        &[(pose, Judge::new(&open, &models))],
    );
    let light = PreparedLight::from_bytes(&light.to_bytes()).unwrap();
    assert_eq!(light.poses, [pose]);
    let sources = Source::all(&shut, &[shut.sun.direction]);
    assert_eq!(light.sources.len(), sources.len() * 2);
    let off = |frame: &Frame, share: f32| {
        let colors = sources.iter().map(|it| it.color(frame));
        let colors: Vec<Vec3> = colors.clone().chain(colors.map(|it| it * share)).collect();
        let reader = Reader::new(&light, &colors);
        let judge = Judge::new(frame, &models);
        let (mut wrong, mut all) = (0.0, 0.0);
        for (place, normal) in places() {
            let right = judge.arriving(place, normal, 4_000, 7);
            wrong += (reader.arriving(place, normal) - right).abs().element_sum();
            all += right.element_sum();
        }
        wrong / all
    };
    let [is_shut, is_open, forgotten] = [off(&shut, 0.0), off(&open, 1.0), off(&open, 0.0)];
    assert!(is_shut < 0.08 && is_open < 0.08, "{is_shut} {is_open}");
    assert!(forgotten > 0.5, "{forgotten}");
}
