//! Pictures from several samples of each pixel, with nothing of those before. Needs a graphics driver; on a
//! computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{
    Art, Frame, Image, Item, PlacedEffect, PlacedHair, PlacedWater, Quality, Renderer,
};
use forja_schema::{
    Camera, Emitter, HAIR_LOCKS, Hair, Look, Pixels, Projection, Shape, Sun, Water,
    even_directions, parse_scene,
};
use glam::{Quat, Vec3};

const SIDE: u32 = 128;
const CLEAN: Quality = Quality {
    clean: true,
    resolution: 1.0,
    steady: false,
    many_lamps: false,
    skip_hidden: false,
    spread: 1,
    fine_models: false,
};
/// One sample of each pixel.
const PLAIN: Quality = Quality { clean: false, ..CLEAN };

fn item(id: u64, x: f32, size: [f32; 3]) -> Item {
    let rotation = Quat::from_rotation_z(0.3).to_array();
    Item { id, shape: Shape::Box, position: [x, 0.0, 0.0], rotation, size, color: [0.9; 3] }
}

/// 32 pixels a metre, on grey, with the same light everywhere.
fn frame(quality: Quality) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
    let sun = Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() };
    // Without it, the plain picture would guess its edges.
    let look = Look { contact_shade: false, smooth_edges: quality.clean, ..Look::default() };
    Frame { sun, look: Some(look), quality, ..Frame::new(camera, [0.1; 3]) }
}

/// Bars that turn little by little, with fires behind them, among them and over them.
fn busy(quality: Quality, step: u16) -> Frame {
    let bars = (0..7_u8).map(|at| Item {
        rotation: Quat::from_rotation_z(f32::from(at) * 0.1 + f32::from(step) * 0.02).to_array(),
        ..item(at.into(), f32::from(at) * 0.5 - 1.5, [0.12, 3.4, 0.1])
    });
    let fire = |(layer, x): (i32, f32)| {
        let emitter = Emitter { effect: "fire".to_string(), start: 0 };
        let item = Item { position: [x, -1.5, 0.6], ..item(20, 0.0, [0.8, 0.1, 0.4]) };
        PlacedEffect { item, layer, seed: 7, emitter, trail: Vec::new() }
    };
    let effects = [(-1, -1.2), (0, 0.0), (1, 1.2)].map(fire).to_vec();
    let tick = u64::from(step) + 60;
    Frame { items: bars.collect(), effects, tick, tick_seconds: 1.0 / 60.0, ..frame(quality) }
}

fn renderer() -> Renderer {
    let mut renderer = Renderer::new().unwrap();
    let effects =
        parse_scene(include_str!("../../../scripts/pictures/flames.json")).unwrap().effects;
    renderer.load(&Art { effects, ..Art::default() }).unwrap();
    renderer
}

fn alone(renderer: &Renderer, frame: &Frame) -> Image {
    renderer.render(frame, SIDE, SIDE).unwrap()
}

/// The difference between two pictures, where a large one counts more than many small ones.
fn difference(a: &Image, b: &Image) -> f64 {
    let steps = a.rgba.iter().zip(&b.rgba).map(|(a, b)| f64::from(a.abs_diff(*b)));
    (steps.map(|it| it * it).sum::<f64>() / a.rgba.len() as f64).sqrt()
}

/// The picture as 64 samples of each pixel say.
fn exact(renderer: &Renderer, frame: &Frame) -> Image {
    const TIMES: u32 = 8;
    let fine = renderer.render(frame, SIDE * TIMES, SIDE * TIMES).unwrap();
    let light = |byte: u8| (f64::from(byte) / 255.0) * (f64::from(byte) / 255.0);
    let part = |x: u32, y: u32, part: usize| {
        let spots = (0..TIMES * TIMES).map(|it| (x * TIMES + it % TIMES, y * TIMES + it / TIMES));
        let all = spots.map(|(x, y)| light(fine.rgba[(y * SIDE * TIMES + x) as usize * 4 + part]));
        ((all.sum::<f64>() / f64::from(TIMES * TIMES)).sqrt() * 255.0).round() as u8
    };
    let pixels = (0..SIDE * SIDE).flat_map(|at| (0..4).map(move |it| (at, it)));
    Image {
        rgba: pixels.map(|(at, it)| part(at % SIDE, at / SIDE, it)).collect(),
        ..alone(renderer, frame)
    }
}

/// How far the clean picture and the plain one are from the exact one.
fn mistakes(renderer: &Renderer, scene: impl Fn(Quality) -> Frame) -> [f64; 2] {
    let exact = exact(renderer, &Frame { quality: PLAIN, ..scene(PLAIN) });
    [CLEAN, PLAIN].map(|quality| difference(&alone(renderer, &scene(quality)), &exact))
}

#[test]
fn a_clean_picture_has_nothing_of_those_before() {
    let renderer = renderer();
    for resolution in [1.0, 0.7] {
        let quality = Quality { resolution, ..CLEAN };
        for step in 0..4 {
            let next = renderer.render_next(&busy(quality, step), SIDE, SIDE).unwrap();
            assert!(next == alone(&renderer, &busy(quality, step)), "{resolution} {step}");
        }
    }
}

/// Everything that needs textures of its own to be drawn, seen from a place that goes aside.
fn full(quality: Quality, step: u16) -> Frame {
    let projection = Projection::Perspective { fov_degrees: 50.0 };
    let position = [f32::from(step) * 0.4 - 1.5, 2.0, 5.0];
    let camera = Camera { position, target: [0.0; 3], projection };
    let water =
        Water { waves: 0.3, clarity: 2.0, foam: 0.2, direction: [1.0, 0.0], flow: [0.0; 2] };
    let basin = Item { position: [0.0, -1.0, 0.0], ..item(30, 0.0, [6.0, 1.0, 6.0]) };
    let look = Look { glow: 0.5, mirrors: true, bounced_light: true, ..Look::default() };
    let busy = busy(quality, step);
    let waters = vec![PlacedWater { water, item: basin }];
    let sun = Sun { color: [3.0; 3], ..Sun::default() };
    Frame { camera, waters, sun, look: Some(look), ..busy }
}

#[test]
fn a_picture_shows_nothing_of_the_textures_that_it_uses_again() {
    let used = renderer();
    for (step, quality) in
        [CLEAN, PLAIN, Quality { resolution: 0.7, ..CLEAN }].into_iter().enumerate()
    {
        let step = u16::try_from(step).unwrap();
        alone(&used, &full(quality, step + 5));
        alone(&used, &full(quality, step + 9));
        let image = alone(&used, &full(quality, step));
        assert!(image == alone(&renderer(), &full(quality, step)), "{quality:?}");
    }
}

#[test]
fn a_clean_picture_is_close_to_one_of_many_samples() {
    let renderer = renderer();
    let bars = |quality| Frame { effects: Vec::new(), ..busy(quality, 3) };
    // Fewer pixels leave out part of what the exact one has.
    let few = |quality| bars(Quality { resolution: 0.6, ..quality });
    for (name, times, [clean, plain]) in [
        ("bars", 2.0, mistakes(&renderer, bars)),
        ("with fire", 2.0, mistakes(&renderer, |quality| busy(quality, 3))),
        ("enlarged", 1.25, mistakes(&renderer, few)),
    ] {
        assert!(plain > 5.0 && clean * times < plain, "{name}: {clean} {plain}");
    }
}

#[test]
fn a_line_thinner_than_a_pixel_stays_whole_in_each_picture() {
    let renderer = renderer();
    // The weakest row of the line, from 0 when it is missing there.
    let weakest = |quality, x: f32| {
        let scene = Frame { items: vec![item(1, x, [0.015, 3.0, 0.1])], ..frame(quality) };
        let picture = alone(&renderer, &scene);
        let row = |y: u32| &picture.rgba[(y * SIDE * 4) as usize..][..SIDE as usize * 4];
        let ground = row(0)[0];
        (30..98).map(|y| row(y).chunks(4).map(|it| it[0]).max().unwrap() - ground).min().unwrap()
    };
    for step in 0..8_u8 {
        let x = f32::from(step) / 256.0;
        assert!(weakest(CLEAN, x) > 20, "{step}: {}", weakest(CLEAN, x));
    }
    assert!(weakest(PLAIN, 0.0) < 5);
}

#[test]
fn a_flat_colour_stays_exact() {
    let renderer = renderer();
    let wall = |quality| Frame { items: vec![item(1, 0.0, [9.0, 9.0, 0.1])], ..frame(quality) };
    let [clean, plain] = [CLEAN, PLAIN].map(|quality| alone(&renderer, &wall(quality)));
    let worst = clean.rgba.iter().zip(&plain.rgba).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst <= Some(1), "{worst:?}");
}

#[test]
fn hair_hides_the_fire_behind_it() {
    let renderer = renderer();
    let at = Vec3::new(0.0, -0.8, 2.5);
    let hair = Hair {
        clump: 0.0,
        messy: 0.0,
        length: 0.3,
        strands: 40_000,
        stiffness: 1.0,
        curl: 0.0,
        tip_color: None,
        guides: Vec::new(),
    };
    let lock = |root: [f32; 3]| {
        (0..4).map(move |part| (at + Vec3::from(root) * (0.5 + part as f32 * 0.1)).to_array())
    };
    let points = even_directions(HAIR_LOCKS).into_iter().flat_map(lock).collect();
    let item = Item { position: at.into(), ..item(30, 0.0, [1.0; 3]) };
    let fur = PlacedHair { hair, item, points, row: 4, on: None };
    let scene = Frame { hairs: vec![fur], ..busy(CLEAN, 3) };
    let cold = Frame { effects: Vec::new(), ..scene.clone() };
    let [fire, cold] = [scene, cold].map(|frame| alone(&renderer, &frame));
    // Beside the middle of the ball, where each hair is seen from its tip.
    let middle = |image: &Image| {
        let rows = (80..98_u32).map(|y| ((y * SIDE + 68) * 4) as usize);
        rows.flat_map(|start| image.rgba[start..start + 12 * 4].to_vec()).collect::<Vec<u8>>()
    };
    let far = middle(&fire).iter().zip(middle(&cold)).filter(|(a, b)| a.abs_diff(*b) > 6).count();
    assert!(fire != cold && far < 10, "{far}");
}

#[test]
fn pixel_art_does_not_change() {
    let draw = |quality| {
        let mut renderer = Renderer::new().unwrap();
        let pixels = Some(Pixels { width: 32, height: 32, palette: Vec::new() });
        renderer.load(&Art { pixels, ..Art::default() }).unwrap();
        alone(&renderer, &Frame { items: vec![item(1, 0.0, [0.7; 3])], ..frame(quality) })
    };
    assert!(draw(CLEAN) == draw(PLAIN));
}
