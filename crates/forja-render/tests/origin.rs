//! Pictures far from the origin of the level. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

use forja_render::{
    Art, Frame, Image, Item, PastPlace, PlacedCloth, PlacedEffect, PlacedHair, PlacedHole,
    PlacedLamp, PlacedRipple, PlacedSmoke, PlacedWater, Renderer,
};
use forja_schema::{
    Camera, Cloth, Effect, Emitter, Fog, Hair, Lamp, Look, Projection, Shape, Sun, Water,
};
use glam::Vec3;
use serde_json::json;

const SIDE: u32 = 128;
const UNTURNED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A floor, a ball, a lamp, water with a ring, smoke with a hole, cloth, hair and particles around `at`.
fn scene(at: Vec3) -> Frame {
    // In 64ths of a metre, which are exact everywhere in a level.
    let place =
        |x: f32, y: f32, z: f32| (at + (Vec3::new(x, y, z) * 64.0).round() / 64.0).to_array();
    let item = |id, position, size, color| Item {
        id,
        shape: Shape::Box,
        position,
        rotation: UNTURNED,
        size,
        color,
    };
    let camera = Camera {
        position: place(1.0, 3.0, 9.0),
        target: place(0.0, 0.5, 0.0),
        projection: Projection::Perspective { fov_degrees: 60.0 },
    };
    let water =
        Water { waves: 0.1, clarity: 2.0, foam: 0.5, direction: [1.0, 0.0], flow: [0.0; 2] };
    let ball = item(2, place(0.0, 1.0, 0.0), [1.5; 3], [0.8, 0.1, 0.1]);
    let point = |index: u16| {
        place(f32::from(index % 5) * 0.25 + 1.5, 2.5 - f32::from(index / 5) * 0.25, 1.0)
    };
    let hair: Hair = serde_json::from_value(json!({"length": 0.3})).unwrap();
    let head = Vec3::new(-2.0, 2.0, 1.0);
    let locks = hair.roots().into_iter().flat_map(|root| {
        let root = Vec3::from(root);
        (0..12_u8).map(move |part| {
            let along = head + root * (0.5 + f32::from(part) * 0.03);
            place(along.x, along.y, along.z)
        })
    });
    let past = |tick, x| PastPlace { tick, position: place(x, 1.0, 2.0), rotation: UNTURNED };
    Frame {
        items: vec![
            item(1, place(0.0, -0.5, 0.0), [20.0, 1.0, 20.0], [0.7; 3]),
            Item { shape: Shape::Ball, ..ball },
        ],
        sun: Sun { direction: [0.5, 1.0, 0.3], ambient: [0.2; 3], shadows: true, ..Sun::default() },
        look: Some(Look { bounced_light: false, ..Look::default() }),
        lamps: vec![PlacedLamp {
            lamp: Lamp { reach: 8.0, color: [2.0, 1.0, 0.5], ..Lamp::default() },
            item: item(3, place(-1.5, 1.5, 1.5), [0.1; 3], [1.0; 3]),
        }],
        waters: vec![PlacedWater {
            water,
            item: item(4, place(4.0, -0.25, 3.0), [4.0, 1.0, 4.0], [0.0, 0.2, 0.3]),
        }],
        ripples: vec![PlacedRipple {
            position: place(3.5, 0.25, 3.0),
            radius: 0.3,
            height: 0.1,
            age: 0.5,
        }],
        smokes: vec![PlacedSmoke {
            corner: place(-5.0, 0.0, -4.0),
            side: 0.5,
            size: [6; 3],
            amounts: vec![200; 216],
            strength: 1.0,
            visibility: 2.0,
            color: [1.0; 3],
        }],
        smoke_holes: vec![PlacedHole {
            from: place(-3.5, 1.5, 0.0),
            to: place(-3.5, 1.5, -5.0),
            radius: 0.5,
        }],
        cloths: vec![PlacedCloth {
            cloth: Cloth::default(),
            coat: None,
            item: item(5, place(2.0, 2.0, 1.0), [1.0; 3], [0.1, 0.6, 0.2]),
            points: (0..25).map(point).collect(),
            row: 5,
            on: None,
        }],
        hairs: vec![PlacedHair {
            hair: hair.clone(),
            item: item(6, place(-2.0, 2.0, 1.0), [1.0; 3], [0.4, 0.2, 0.1]),
            points: locks.collect(),
            row: 12,
            on: None,
        }],
        effects: vec![PlacedEffect {
            emitter: Emitter { effect: "sparks".to_string(), start: 0 },
            item: item(7, place(0.0, 1.0, 2.0), [0.5; 3], [1.0; 3]),
            layer: 0,
            seed: 1,
            trail: vec![past(0, -2.0), past(60, 0.0)],
        }],
        tick: 60,
        tick_seconds: 1.0 / 60.0,
        ..Frame::new(camera, [0.1, 0.2, 0.4])
    }
}

fn draw(frame: &Frame) -> Image {
    let sparks = json!({"count": 50, "life": 1, "size": [0.2, 0.1], "color": [[1, 0.8, 0.2], [1, 0, 0]], "trail": true});
    let sparks: Effect = serde_json::from_value(sparks).unwrap();
    let art = Art { effects: [("sparks".to_string(), sparks)].into(), ..Art::default() };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

#[test]
fn a_picture_is_the_same_however_far_from_the_origin() {
    let near = draw(&scene(Vec3::ZERO));
    for at in [Vec3::new(98_304.0, -65_536.0, 0.0), Vec3::new(-49_152.0, 98_304.0, 81_920.0)] {
        assert!(draw(&scene(at)) != near, "{at}: a graphics card loses the millimetres there");
        assert!(draw(&scene(at).measured_from_near()) == near, "{at}");
    }
}

#[test]
fn a_picture_is_measured_from_the_origin_while_it_may() {
    let eye = |frame: Frame| frame.measured_from_near().camera.position;
    let far = Vec3::splat(65_536.0);
    assert_eq!(eye(scene(Vec3::splat(8_000.0))), [8_001.0, 8_003.0, 8_009.0], "it is near");
    assert_eq!(eye(scene(far)), [1.0, 3.0, 9.0]);
    let fog =
        Fog { height: Some(10.0), ..serde_json::from_value(json!({"visibility": 90})).unwrap() };
    let foggy = Frame { fog: Some(fog), ..scene(far) };
    assert_eq!(eye(foggy), [1.0, 65_539.0, 9.0], "the fog has heights of the level");
    let look = Look { prepared_light: Some("light".to_string()), ..Look::default() };
    let lit = Frame { look: Some(look), ..scene(far) };
    assert_eq!(eye(lit), [65_537.0, 65_539.0, 65_545.0], "its light has places of the level");
}
