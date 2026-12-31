//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::disallowed_methods,
    clippy::indexing_slicing,
    clippy::unwrap_used
)]

use forja_assets::Texture;
use forja_render::{Art, Frame, Image, Item, PlacedMap, PlacedSprite, Renderer, SheetArt};
use forja_schema::{
    Animation, Blend, Camera, Look, Paint, Projection, Shape, Sheet, Sprite, Sun, TileMap,
};
use glam::Quat;

/// Pixels of a side of the picture, which shows 4 metres.
const SIDE: u32 = 64;
const BACKGROUND: [f32; 3] = [0.0, 0.0, 1.0];
const RED: [f32; 3] = [1.0, 0.0, 0.0];
const WHITE: [f32; 3] = [1.0; 3];
const NONE: Paint = Paint { layer: 0, opacity: 1.0, blend: Blend::Over };

/// What a blend does with the light behind and its own.
type Way = fn(f32, f32) -> f32;

/// An image of `side` x `side` pixels in white, with the opacity that `alpha` says. What is clear is
/// green, which nobody should see.
fn sheet(side: u32, smooth: bool, alpha: impl Fn(u32, u32) -> u8) -> SheetArt {
    let places = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
    let colour = |(x, y)| match alpha(x, y) {
        0 => [0, 255, 0, 0],
        alpha => [255, 255, 255, alpha],
    };
    let still = Animation { cells: vec![0], ticks: 10, once: false };
    SheetArt {
        sheet: Sheet {
            image: "a.png".to_string(),
            relief: None,
            smooth,
            thick: false,
            volume: 0.0,
            lit: false,
            cell: [side, side],
            animations: [("still".to_string(), still)].into(),
        },
        image: Texture { width: side, height: side, rgba: places.flat_map(colour).collect() },
        relief: None,
    }
}

fn art() -> Art {
    let map = TileMap {
        platforms: String::new(),
        rim: None,
        sheet: "smooth".to_string(),
        legend: [("#".to_string(), "still".to_string())].into(),
        rows: vec!["###".to_string(); 3],
    };
    let half = |x, _| if x < 4 { 0 } else { 255 };
    let sheets = [
        ("pixels", sheet(8, false, |_, _| 255)),
        ("smooth", sheet(8, true, |_, _| 255)),
        ("glass", sheet(8, true, |_, _| 128)),
        ("faint", sheet(8, true, |_, _| 100)),
        ("half", sheet(8, true, half)),
        ("stripes", sheet(64, true, |x, _| if x % 2 == 0 { 0 } else { 255 })),
    ];
    Art {
        sheets: sheets.map(|(name, sheet)| (name.to_string(), sheet)).into(),
        maps: [("m".to_string(), map)].into(),
        blends: vec![Blend::Over, Blend::Multiply],
        ..Art::default()
    }
}

fn item(position: [f32; 3], side: f32, color: [f32; 3]) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 0, shape: Shape::Box, position, rotation, size: [side, side, 0.1], color }
}

fn sprite(sheet: &str, item: Item, paint: Paint) -> PlacedSprite {
    let (sheet, animation) = (sheet.to_string(), "still".to_string());
    PlacedSprite {
        sprite: Sprite { sheet, animation, start: 0, flipped: false },
        item,
        paint,
        blocks_light: false,
    }
}

fn frame(sprites: Vec<PlacedSprite>) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
    Frame { sprites, ..Frame::new(camera, BACKGROUND) }
}

fn draw(frame: &Frame) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art()).unwrap();
    renderer.render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

fn middle(image: &Image) -> [u8; 3] {
    pixel(image, SIDE / 2, SIDE / 2)
}

/// How a picture stores light.
fn stored(light: [f32; 3]) -> [u8; 3] {
    light.map(|light| {
        let light = light.clamp(0.0, 1.0);
        let curved = 1.055 * light.powf(1.0 / 2.4) - 0.055;
        let value = if light <= 0.003_130_8 { light * 12.92 } else { curved };
        (value * 255.0).round() as u8
    })
}

fn assert_near(one: [u8; 3], other: [u8; 3], what: &str) {
    let is_near = one.iter().zip(other).all(|(one, other)| one.abs_diff(other) <= 2);
    assert!(is_near, "{what}: {one:?} is not {other:?}");
}

#[test]
fn a_half_transparent_image_lets_see_half_of_what_is_behind() {
    let glass = |paint| frame(vec![sprite("glass", item([0.0; 3], 2.0, RED), paint)]);
    let half = 128.0 / 255.0;
    assert_near(middle(&draw(&glass(NONE))), stored([half, 0.0, 1.0 - half]), "its image");
    let fainter = draw(&glass(Paint { opacity: 0.5, ..NONE }));
    assert_near(middle(&fainter), stored([half / 2.0, 0.0, 1.0 - half / 2.0]), "with its opacity");

    let pixels = sprite("pixels", item([0.0; 3], 2.0, RED), Paint { opacity: 0.25, ..NONE });
    let image = draw(&frame(vec![pixels]));
    assert_near(middle(&image), stored([0.25, 0.0, 0.75]), "an image in pixels");
}

#[test]
fn an_edge_goes_little_by_little_without_the_colour_of_clear_pixels() {
    let image = draw(&frame(vec![sprite("half", item([0.0; 3], 4.0, WHITE), NONE)]));
    let row: Vec<_> = (0..SIDE).map(|x| pixel(&image, x, SIDE / 2)).collect();
    assert_eq!((row[8], row[56]), ([0, 0, 255], [255; 3]));
    // One of its pixels is 8 of the picture.
    let between: Vec<_> = row.iter().filter(|it| it[0] > 0 && it[0] < 255).collect();
    assert!((6..=9).contains(&between.len()), "{row:?}");
    assert!(row.is_sorted_by_key(|it| it[0]), "{row:?}");
    assert!(row.iter().all(|it| it[0].abs_diff(it[1]) <= 1), "no green: {row:?}");
}

#[test]
fn a_small_drawing_shows_the_average_of_its_pixels() {
    // Four of its pixels in each one of the picture.
    let image = draw(&frame(vec![sprite("stripes", item([0.0; 3], 1.0, WHITE), NONE)]));
    for x in 26..38 {
        assert_near(pixel(&image, x, SIDE / 2), stored([0.5, 0.5, 1.0]), "at {x}");
    }
}

#[test]
fn copies_side_by_side_leave_no_line() {
    let copy = |x| sprite("smooth", item([x, 0.0, 0.0], 1.3, WHITE), NONE);
    let copies = draw(&frame(vec![copy(-1.3), copy(0.0), copy(1.3)]));
    let map = PlacedMap {
        map: "m".to_string(),
        changes: Default::default(),
        item: item([0.0; 3], 3.9, WHITE),
        paint: NONE,
        blocks_light: false,
    };
    let map = draw(&Frame { maps: vec![map], ..frame(vec![]) });
    for x in 2..62 {
        assert_eq!(pixel(&copies, x, SIDE / 2), [255; 3], "copies, at {x}");
        assert_eq!(pixel(&map, x, SIDE / 2), [255; 3], "tiles, across, at {x}");
        assert_eq!(pixel(&map, SIDE / 2, x), [255; 3], "tiles, down, at {x}");
    }
}

#[test]
fn each_blend_mixes_its_way() {
    let (back, front) = ([0.5, 0.25, 0.75], [0.25, 0.5, 0.5]);
    let of = |mix: Way| [0, 1, 2].map(|it| mix(back[it], front[it]));
    let ways: [(Blend, Way); 4] = [
        (Blend::Over, |_, front| front),
        (Blend::Add, |back, front| back + front),
        (Blend::Multiply, |back, front| back * front),
        (Blend::Screen, |back, front| back + front - back * front),
    ];
    for sheet in ["pixels", "smooth"] {
        for (blend, mix) in ways {
            let behind = sprite("pixels", item([0.0; 3], 3.0, back), NONE);
            let over = |opacity| {
                let paint = Paint { blend, opacity, ..NONE };
                let over = sprite(sheet, item([0.0, 0.0, 1.0], 2.0, front), paint);
                middle(&draw(&frame(vec![over, behind.clone()])))
            };
            assert_near(over(1.0), stored(of(mix)), &format!("{sheet}, {blend:?}"));
            let half = [0, 1, 2].map(|it| f32::midpoint(back[it], of(mix)[it]));
            assert_near(over(0.5), stored(half), &format!("half of {sheet}, {blend:?}"));
        }
    }
}

#[test]
fn a_layer_goes_before_the_distance() {
    let solid = |z| sprite("pixels", item([0.0, 0.0, z], 2.0, WHITE), NONE);
    let red =
        |z, layer, sheet| sprite(sheet, item([0.0, 0.0, z], 2.0, RED), Paint { layer, ..NONE });
    for sheet in ["pixels", "smooth"] {
        let seen = |z, layer| middle(&draw(&frame(vec![red(z, layer, sheet), solid(0.0)])));
        assert_eq!(seen(1.0, 0), [255, 0, 0], "nearer");
        assert_eq!(seen(-1.0, 0), [255; 3], "farther");
        assert_eq!(seen(-1.0, 1), [255, 0, 0], "farther, in a layer over it");
        assert_eq!(seen(1.0, -1), [255; 3], "nearer, in a layer under it");
        // Under everything, but over the background.
        let alone = middle(&draw(&frame(vec![red(1.0, -1, sheet)])));
        assert_eq!(alone, [255, 0, 0]);
    }
    let green =
        sprite("smooth", item([0.0, 0.0, 2.0], 2.0, [0.0, 1.0, 0.0]), Paint { layer: 3, ..NONE });
    let image = draw(&frame(vec![red(-2.0, 4, "pixels"), green, solid(0.0)]));
    assert_eq!(middle(&image), [255, 0, 0], "the highest layer goes last");
}

#[test]
fn what_is_farther_goes_first_whatever_the_order_they_come_in() {
    let glass = |z, color| sprite("glass", item([0.0, 0.0, z], 2.0, color), NONE);
    let sprites = vec![glass(1.0, RED), glass(-1.0, WHITE), glass(0.0, [0.0, 1.0, 0.0])];
    let one = draw(&frame(sprites.clone()));
    let other = draw(&frame(sprites.into_iter().rev().collect()));
    assert_eq!(one.rgba, other.rgba);
    let [red, green, _] = middle(&one);
    assert!(red > green, "the nearest is red");
}

#[test]
fn what_hides_most_of_the_light_has_a_shadow() {
    let shade = |sheet: &str, paint| {
        let sun = Sun {
            direction: [1.0, 0.0, 1.0],
            color: [1.0; 3],
            ambient: [0.0; 3],
            shadows: true,
            ..Sun::default()
        };
        // The wall has its shadow to the left, where the sprite does not hide it.
        let sprites = vec![sprite(sheet, item([0.5, 0.0, 1.0], 0.8, RED), paint)];
        let wall = item([0.0, 0.0, -0.5], 6.0, WHITE);
        let look = Some(Look::default());
        let image = draw(&Frame { sun, items: vec![wall], look, ..frame(sprites) });
        pixel(&image, 17, SIDE / 2)[0]
    };
    let lit = shade("half", Paint { layer: 0, opacity: 0.1, blend: Blend::Over });
    assert!(lit > 100, "{lit}");
    for (sheet, paint, has_shadow) in [
        ("pixels", NONE, true),
        ("smooth", NONE, true),
        ("smooth", Paint { opacity: 0.6, ..NONE }, true),
        ("smooth", Paint { opacity: 0.4, ..NONE }, false),
        ("pixels", Paint { opacity: 0.4, ..NONE }, false),
        ("faint", NONE, false),
        ("smooth", Paint { blend: Blend::Add, ..NONE }, false),
    ] {
        let light = shade(sheet, paint);
        assert_eq!(light < lit / 2, has_shadow, "{sheet} {paint:?}: {light} of {lit}");
    }
}
