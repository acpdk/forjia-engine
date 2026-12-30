//! Cloth and hair on a picture. Needs a graphics driver; on a computer without a graphics card,
//! Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

#[path = "../../forja-assets/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;

use common::arm;
use forja_assets::Model;
use forja_render::{
    Art, Frame, Image, Item, MaterialArt, OnBone, PlacedCloth, PlacedHair, PlacedLamp, PlacedModel,
    Renderer,
};
use forja_schema::{
    Camera, Cloth, Coat, Cover, HAIR_LOCKS, Hair, Lamp, Look, ModelAnimation, Projection, Shape,
    Sun,
};
use glam::Vec3;
use serde_json::json;

const SIDE: u32 = 128;

/// 32 pixels a metre, on black.
fn frame() -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let sun = Sun { color: [0.0; 3], ambient: [0.5; 3], ..Sun::default() };
    Frame { sun, ..Frame::new(camera, [0.0; 3]) }
}

fn item(id: u64, position: Vec3, size: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id, shape: Shape::Box, position: position.into(), rotation, size, color: [0.8; 3] }
}

/// A flat square cloth of a metre.
fn sheet(at: Vec3) -> PlacedCloth {
    let point = |index: usize| {
        let [column, row] = [index % 5, index / 5].map(|it| it as f32 / 4.0 - 0.5);
        (at + Vec3::new(column, -row, 0.0)).to_array()
    };
    PlacedCloth {
        cloth: Cloth { thinness: 0.0, ..Cloth::default() },
        coat: None,
        item: item(1, at, [1.0; 3]),
        points: (0..25).map(point).collect(),
        row: 5,
        on: None,
    }
}

/// A ball of straight fur, a metre wide without it.
fn fur(at: Vec3, strands: u32) -> PlacedHair {
    let hair = Hair {
        length: 0.3,
        cover: Cover::All,
        strands,
        stiffness: 1.0,
        curl: 0.0,
        tip_color: None,
        guides: Vec::new(),
    };
    let lock = |root: [f32; 3]| {
        let root = Vec3::from(root);
        (0..4).map(move |part| (at + root * (0.5 + part as f32 * 0.1)).to_array())
    };
    let points = Cover::All.roots(HAIR_LOCKS).into_iter().flat_map(lock).collect();
    PlacedHair { hair, item: item(1, at, [1.0; 3]), points, row: 4, on: None }
}

fn renderer() -> Renderer {
    let mut renderer = Renderer::new().unwrap();
    let mut glb = arm();
    glb.document["nodes"][1]["name"] = json!("Shoulder");
    let models = [("arm".to_string(), Model::from_glb(&glb.finish()).unwrap())].into();
    let looks = vec![Look { bounced_light: true, ..Look::default() }];
    renderer.load(&Art { models, looks, ..Art::default() }).unwrap();
    renderer
}

fn draw(renderer: &Renderer, frame: &Frame) -> Image {
    renderer.render(frame, SIDE, SIDE).unwrap()
}

/// The red of the pixel that shows a place.
fn red(image: &Image, x: f32, y: f32) -> u8 {
    let [column, row] = [x, -y].map(|it| ((it / 4.0 + 0.5) * SIDE as f32) as usize);
    image.rgba[(row * SIDE as usize + column) * 4]
}

/// How bright a square is around a place, on average.
fn mean(image: &Image, [x, y]: [f32; 2], half: f32) -> f32 {
    let steps = || (-8_i8..=8).map(|step| f32::from(step) / 8.0 * half);
    let all = steps().flat_map(|a| steps().map(move |b| [x + a, y + b]));
    all.map(|[x, y]| f32::from(red(image, x, y))).sum::<f32>() / 289.0
}

#[test]
fn a_cloth_is_drawn_where_its_points_are_and_light_goes_through_a_thin_one() {
    let renderer = renderer();
    let of = |thinness, toward: f32| {
        let mut cloth = sheet(Vec3::new(0.5, 0.0, 0.0));
        cloth.cloth.thinness = thinness;
        let sun = Sun {
            direction: [0.0, 0.0, toward],
            color: [1.0; 3],
            ambient: [0.0; 3],
            shadows: true,
        };
        draw(&renderer, &Frame { sun, cloths: vec![cloth], ..frame() })
    };
    let front = of(0.0, 1.0);
    for (x, y, is_cloth) in [(0.5, 0.0, true), (0.05, 0.45, true), (0.95, -0.45, true)]
        .into_iter()
        .chain([(-0.1, 0.0, false), (1.1, 0.0, false), (0.5, 0.6, false)])
    {
        assert_eq!(red(&front, x, y) > 100, is_cloth, "{x} {y}: {}", red(&front, x, y));
    }
    // With the sun behind it.
    assert_eq!(red(&of(0.0, -1.0), 0.5, 0.0), 0);
    assert!(red(&of(0.6, -1.0), 0.5, 0.0) > 100);
}

#[test]
fn hair_covers_what_is_under_it_from_near_and_from_far() {
    let renderer = renderer();
    let seen = |strands, height: f32| {
        let projection = Projection::Orthographic { height };
        let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
        let look = Some(Look { steady: true, ..Look::default() });
        // What is under it is black, and would be seen in the gaps.
        let ball = Item { shape: Shape::Ball, color: [0.0; 3], ..item(2, Vec3::ZERO, [1.0; 3]) };
        let hairs = vec![fur(Vec3::ZERO, strands)];
        let frame = Frame { camera, look, items: vec![ball], hairs, ..frame() };
        // The same part of the ball.
        mean(&draw(&renderer, &frame), [0.0; 2], 0.2 * 4.0 / height)
    };
    let near = seen(20_000, 2.0);
    assert!(near > 60.0, "{near}");
    for (strands, height) in [(20_000, 4.0), (20_000, 16.0), (2_000, 2.0)] {
        let other = seen(strands, height);
        assert!((other / near - 1.0).abs() < 0.3, "{strands} {height}: {other} {near}");
    }
}

#[test]
fn cloth_and_hair_cast_a_shadow() {
    let renderer = renderer();
    // The light falls to the right and backwards, on a wall a metre behind.
    let sun =
        Sun { direction: [-1.0, 0.0, 1.0], color: [1.0; 3], ambient: [0.0; 3], shadows: true };
    let wall = || item(0, Vec3::new(0.0, 0.0, -1.5), [4.0, 4.0, 0.1]);
    let empty = Frame { sun, items: vec![wall()], ..frame() };
    let at = Vec3::new(-0.7, 0.0, 0.0);
    let cloth = Frame { cloths: vec![sheet(at)], ..empty.clone() };
    let hair = Frame { hairs: vec![fur(at, 20_000)], ..empty.clone() };
    let light = |frame: &Frame| mean(&draw(&renderer, frame), [0.75, 0.0], 0.1);
    let lit = light(&empty);
    assert!(lit > 100.0);
    // Some of it goes between the hairs, because nothing is under them.
    for (frame, share) in [(cloth, 0.1), (hair, 0.7)] {
        assert!(light(&frame) < lit * share, "{} {lit}", light(&frame));
    }
}

#[test]
fn a_bone_carries_a_cloth_and_a_hair() {
    let renderer = renderer();
    let slide = ModelAnimation { once: true, ..ModelAnimation::new("arm_slide", 0) };
    let mut model = item(7, Vec3::new(0.0, 0.0, -1.0), [2.0; 3]);
    model.color = [0.0; 3];
    let model = PlacedModel {
        model: "arm".to_string(),
        coat: None,
        animation: Some(slide),
        expression: BTreeMap::new(),
        item: model,
    };
    let on = Some(OnBone { model: 7, bone: "shoulder".to_string() });
    let at = Vec3::new(-1.0, 0.0, 0.0);
    let cloth = PlacedCloth { on: on.clone(), ..sheet(at) };
    let hair = PlacedHair { on, ..fur(at, 20_000) };
    let of = |cloths, hairs, tick| {
        let models = vec![model.clone()];
        let frame = Frame { models, cloths, hairs, tick, tick_seconds: 0.5, ..frame() };
        let image = draw(&renderer, &frame);
        [-1.0, 1.0].map(|x| mean(&image, [x, 0.0], 0.1) > 40.0)
    };
    // The bone goes two metres to the right in half a second.
    for (tick, expected) in [(0, [true, false]), (1, [false, true])] {
        assert_eq!(of(vec![cloth.clone()], Vec::new(), tick), expected);
        assert_eq!(of(Vec::new(), vec![hair.clone()], tick), expected);
    }
}

#[test]
fn cloth_and_hair_that_move_are_as_sharp_as_when_they_are_still() {
    let renderer = renderer();
    // The last picture of 20 that follow each other against the same one alone.
    let lag = |frame: &dyn Fn(f32) -> Frame| {
        let steady = |step: u16| {
            let look = Look { steady: true, contact_shade: false, ..Look::default() };
            Frame { look: Some(look), ..frame(f32::from(step) * 0.05 - 0.5) }
        };
        let last = (0..20).map(|step| renderer.render_next(&steady(step), SIDE, SIDE).unwrap());
        let (last, alone) = (last.last().unwrap(), draw(&renderer, &steady(19)));
        let sum: f32 =
            last.rgba.iter().zip(&alone.rgba).map(|(a, b)| f32::from(a.abs_diff(*b))).sum();
        sum / last.rgba.len() as f32
    };
    let cloth = |id| {
        lag(&|x| {
            let mut cloth = sheet(Vec3::new(x, 0.0, 0.0));
            cloth.points.iter_mut().for_each(|it| it[0] = (it[0] - x) * 0.1 + x);
            cloth.item.id = id;
            Frame { cloths: vec![cloth], ..frame() }
        })
    };
    let hair = |id| {
        lag(&|x| {
            let mut hair = fur(Vec3::new(x, 0.0, 0.0), 300);
            hair.item.id = id;
            Frame { hairs: vec![hair], ..frame() }
        })
    };
    // Without a number nobody knows where it was, and it leaves a trail.
    let [cloth, unknown_cloth, hair, unknown_hair] = [cloth(1), cloth(0), hair(1), hair(0)];
    assert!(cloth < unknown_cloth * 0.5, "{cloth} {unknown_cloth}");
    assert!(hair < unknown_hair * 0.6, "{hair} {unknown_hair}");
}

#[test]
fn cloth_and_hair_are_seen_with_any_look_and_in_rooms() {
    let renderer = renderer();
    let looks = [
        Look { bounced_light: true, ..Look::default() },
        Look { many_lamps: true, steady: true, ..Look::default() },
        Look { mirrors: true, contact_shade: true, ..Look::default() },
    ];
    for look in looks {
        let lamp = Lamp { color: [9.0; 3], reach: 9.0, shadows: true, ..Lamp::default() };
        let frame = Frame {
            look: Some(look.clone()),
            lamps: vec![PlacedLamp { lamp, item: item(3, Vec3::Z * 3.0, [0.1; 3]) }],
            rooms: vec![item(4, Vec3::ZERO, [8.0; 3])],
            cloths: vec![sheet(Vec3::X)],
            hairs: vec![fur(-Vec3::X, 20_000)],
            ..frame()
        };
        let image = draw(&renderer, &frame);
        let [cloth, hair, nothing] = [1.0, -1.0, 0.0].map(|x| mean(&image, [x, 0.0], 0.1));
        assert!(cloth > 60.0 && hair > 40.0 && nothing < 5.0, "{cloth} {hair} {nothing} {look:?}");
    }
}

/// A renderer with one material, which has the numbers of the cloth of the examples.
fn with_material(source: &str) -> Renderer {
    let numbers = ["satin", "velvet", "thin"].map(|name| (name.to_string(), 0.0.into()));
    let material = MaterialArt {
        source: source.to_string(),
        numbers: numbers.into(),
        images: BTreeMap::new(),
        corners: None,
        sees_behind: false,
        reads_grid: false,
        fills: false,
    };
    material.check().unwrap();
    let mut renderer = Renderer::new().unwrap();
    let materials = [("own".to_string(), material)].into();
    let coated_cloths = ["own".to_string()].into();
    renderer.load(&Art { materials, coated_cloths, ..Art::default() }).unwrap();
    renderer
}

#[test]
fn the_cloth_of_the_examples_looks_like_satin_velvet_and_a_thin_curtain() {
    let renderer = with_material(include_str!("../../../examples/cloth/cloth.wgsl"));
    let frame = |cloth, toward| {
        let sun = Sun {
            direction: [0.6, 0.3, toward],
            color: [0.8; 3],
            ambient: [0.2; 3],
            ..Sun::default()
        };
        Frame { sun, cloths: vec![cloth], ..frame() }
    };
    for (shine, fuzz, thinness) in
        [(0.0, 0.0, 0.0), (1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.1, 0.0, 0.6)]
    {
        let mut plain = sheet(Vec3::ZERO);
        plain.item.color = [0.6, 0.1, 0.2];
        (plain.cloth.shine, plain.cloth.fuzz, plain.cloth.thinness) = (shine, fuzz, thinness);
        let numbers = [("satin", shine), ("velvet", fuzz), ("thin", thinness)];
        let numbers = numbers.map(|(name, it)| (name.to_string(), it.into())).into();
        let own = PlacedCloth {
            coat: Some(Coat { name: "own".to_string(), numbers }),
            ..sheet(Vec3::ZERO)
        };
        let own = PlacedCloth { item: plain.item, ..own };
        // From its front and from behind.
        for toward in [1.0, -1.0] {
            let [own, plain] =
                [own.clone(), plain.clone()].map(|it| draw(&renderer, &frame(it, toward)));
            let most = own.rgba.iter().zip(&plain.rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            // Satin reflects its colour nearly, but not exactly, as a metal does.
            assert!(most <= 10, "{shine} {fuzz} {thinness} {toward}: {most}");
        }
    }
}

#[test]
fn a_material_makes_holes_in_a_cloth_and_knows_its_size() {
    // The right half is not there, nor what is lower than half a metre.
    let renderer = with_material(
        "fn surface(at: At, plain: Surface) -> Surface {
            var out = plain;
            out.is_unlit = true;
            if at.uv.x > 0.5 || at.uv.y * at.size.y > 0.5 { out.opacity = 0; }
            return out;
        }",
    );
    let coat = Some(Coat { name: "own".to_string(), numbers: BTreeMap::new() });
    let cloth = PlacedCloth { coat, ..sheet(Vec3::ZERO) };
    let image = draw(&renderer, &Frame { cloths: vec![cloth], ..frame() });
    let seen = [(-0.25, 0.25), (0.25, 0.25), (-0.25, -0.25)].map(|(x, y)| red(&image, x, y) > 100);
    assert_eq!(seen, [true, false, false]);
}
