//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::sync::Arc;

use forja_render::{Frame, Image, Item, PlacedPool, Renderer};
use forja_schema::{Camera, Projection, Shape, Substance, Sun};
use serde_json::json;

const SIDE: u32 = 100;
const RED: [f32; 3] = [0.8, 0.05, 0.05];

fn item(position: [f32; 3], size: [f32; 3], color: [f32; 3]) -> Item {
    Item { id: 0, shape: Shape::Box, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color }
}

/// A pool of 4 x 4 metres around 0 that is full up to its middle of one substance.
fn half_full(substance: serde_json::Value) -> PlacedPool {
    let substance: Substance = serde_json::from_value(substance).unwrap();
    let cells = [40, 40];
    let mut points = Vec::new();
    for row in 0..40_u16 {
        for column in 0..80_u16 {
            let at = |it: u16| f32::from(it) * 0.05 + 0.025;
            let mark = f32::from((column * 37 + row * 91) % 256) / 255.0;
            points.push([at(column), at(row), 0.0, 0.0, mark]);
        }
    }
    PlacedPool {
        item: item([0.0; 3], [4.0, 4.0, 1.0], [1.0; 3]),
        cell: 0.1,
        cells,
        substances: Arc::new([("it".to_string(), substance)].into()),
        points,
        walls: vec![8.0; 42 * 42],
    }
}

/// A red wall behind the pool.
fn frame(pools: Vec<PlacedPool>) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
    Frame {
        items: vec![item([0.0, 0.0, -2.0], [8.0, 8.0, 1.0], RED)],
        sun: Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() },
        pools,
        ..Frame::new(camera, [0.0; 3])
    }
}

fn pixel(image: &Image, [x, y]: [u32; 2]) -> [i32; 3] {
    let start = ((y * SIDE + x) * 4) as usize;
    [0, 1, 2].map(|it| i32::from(image.rgba[start + it]))
}

fn draw(frame: &Frame) -> Image {
    Renderer::new().unwrap().render(frame, SIDE, SIDE).unwrap()
}

/// All the pixels in some rows, added.
fn all_of(image: &Image, rows: std::ops::Range<u32>) -> i64 {
    let all = rows.flat_map(|y| (10..90).map(move |x| [x, y]));
    all.map(|at| pixel(image, at).iter().sum::<i32>()).map(i64::from).sum()
}

#[test]
fn a_pool_is_drawn_only_where_it_has_something() {
    let sand = json!({"density": 1600, "color": [0.1, 0.5, 0.1]});
    let [without, with] = [vec![], vec![half_full(sand)]].map(|it| draw(&frame(it)));
    assert_eq!(pixel(&without, [50, 20]), pixel(&with, [50, 20]), "above it");
    let [red, green, _] = pixel(&with, [50, 80]);
    assert!(green > red + 40, "sand hides the wall: {red} {green}");
}

#[test]
fn what_is_clear_shows_what_is_behind_and_less_the_deeper_it_is() {
    let water = json!({"density": 1000, "color": [0.0, 0.1, 0.2], "clarity": 1});
    let image = draw(&frame(vec![half_full(water)]));
    let [near, deep] = [[50, 56], [50, 92]].map(|at| pixel(&image, at));
    assert!(near[0] > near[1] + 20, "the red wall is seen: {near:?}");
    assert!(near[0] > deep[0] + 15, "{near:?} {deep:?}");
}

#[test]
fn what_gives_light_is_seen_in_the_dark() {
    let dark = |light: f32| {
        let lava = json!({"density": 2700, "color": [1, 0.2, 0.02], "light": light});
        let mut frame = frame(vec![half_full(lava)]);
        frame.sun.ambient = [0.0; 3];
        all_of(&draw(&frame), 55..95)
    };
    assert!(dark(2.0) > dark(0.0) + 200_000, "{} {}", dark(2.0), dark(0.0));
}

#[test]
fn what_is_nearer_hides_a_pool() {
    let mut scene = frame(vec![half_full(json!({"density": 1600, "color": [0.1, 0.5, 0.1]}))]);
    scene.items.push(item([0.0, -1.0, 2.0], [1.0, 1.0, 1.0], [0.05, 0.05, 0.8]));
    let [_, green, blue] = pixel(&draw(&scene), [50, 75]);
    assert!(blue > green + 60, "{green} {blue}");
}

#[test]
fn the_same_pool_gives_the_same_picture_and_its_grains_differ() {
    let sand = |grain: f32| json!({"density": 1600, "color": [0.4, 0.3, 0.2], "grain": grain});
    let [plain, grainy, again] = [0.0, 1.0, 1.0].map(|it| draw(&frame(vec![half_full(sand(it))])));
    assert_eq!(grainy.rgba, again.rgba);
    let spread = |image: &Image| {
        let all = (30..70).flat_map(|x| (70..85).map(move |y| pixel(image, [x, y])[0]));
        let all: Vec<i32> = all.collect();
        all.iter().max().unwrap() - all.iter().min().unwrap()
    };
    assert!(spread(&grainy) > spread(&plain) + 15, "{} {}", spread(&grainy), spread(&plain));
}

#[test]
fn the_longest_pool_fits_in_a_texture() {
    let mut pool = half_full(json!({"density": 1600, "color": [0.1, 0.5, 0.1]}));
    pool.cells = [2048, 32];
    pool.item.size = [204.8, 3.2, 1.0];
    pool.walls = vec![8.0; 2050 * 34];
    // The points are at its left end.
    pool.item.position[0] = 100.4;
    let image = draw(&frame(vec![pool]));
    let [red, green, _] = pixel(&image, [50, 80]);
    assert!(green > red + 40, "{red} {green}");
}
