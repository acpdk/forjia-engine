//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use forja_render::{
    Art, Frame, Image, Item, PlacedLamp, PlacedPuppet, PlacedSprite, Quality, Renderer, SheetArt,
};
use forja_schema::{
    Actor, Animation, Blend, Camera, Lamp, Look, ModelAnimation, Paint, Projection, Puppet, Shape,
    Sheet, Sprite, Sun,
};
use glam::Quat;
use serde_json::{Value, json};

/// Pixels of a side of the picture, which shows 4 metres.
const SIDE: u32 = 64;
const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const WHITE: [u8; 4] = [255; 4];
const CLEAR: [u8; 4] = [255, 255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// Four cells of 8 x 8 pixels: one with a colour in each quarter and a clear one, one white, one
/// red, and one with only a green square of 2 x 2 at its top left.
fn sheet(smooth: bool, relief: Option<[u8; 3]>) -> SheetArt {
    let color = |(x, y): (u32, u32)| match (x / 8, x % 8 < 4, y < 4) {
        (0, true, true) | (2, ..) => RED,
        (0, false, true) => GREEN,
        (0, true, false) => CLEAR,
        (3, ..) if x % 8 < 2 && y < 2 => GREEN,
        (3, ..) => CLEAR,
        _ => WHITE,
    };
    let places = (0..8).flat_map(|y| (0..32).map(move |x| (x, y)));
    let texture = |rgba| Texture { width: 32, height: 8, rgba };
    let drawing = |cell| Animation { cells: vec![cell], ticks: 1, once: false };
    let drawings = [("quarters", 0), ("white", 1), ("red", 2), ("dot", 3)];
    SheetArt {
        sheet: Sheet {
            image: "a.png".to_string(),
            relief: None,
            smooth,
            thick: false,
            volume: 0.0,
            lit: false,
            cell: [8, 8],
            animations: drawings.map(|(name, cell)| (name.to_string(), drawing(cell))).into(),
        },
        image: texture(places.flat_map(color).collect()),
        relief: relief.map(|[x, y, z]| texture([x, y, z, 255].repeat(256))),
    }
}

/// A puppet that hangs from one bone at its feet, unless it has others.
fn puppet(sheet: &str, height: u32, bones: Value, parts: Value) -> Puppet {
    let wave = json!({"ticks": 10, "poses": [
        {"tick": 0, "drawing": {"a": "dot"}, "turn": {"root": 0}, "way": "hold"},
        {"tick": 5, "drawing": {"a": "white"}, "turn": {"root": 90}, "way": "hold"}]});
    let puppet = json!({"sheet": sheet, "height": height, "bones": bones, "parts": parts,
        "animations": {"wave": wave}});
    serde_json::from_value(puppet).unwrap()
}

fn art_with(relief: Option<[u8; 3]>) -> Art {
    let part = |name: &str, drawing: &str| json!({"name": name, "drawing": drawing, "at": [0, 4], "bones": ["root"]});
    let root = || json!({"root": {"at": [0, 0]}});
    let one = |sheet, drawing| puppet(sheet, 8, root(), json!([part("a", drawing)]));
    let two =
        |sheet, back, front| puppet(sheet, 8, root(), json!([part("a", back), part("b", front)]));
    let arm = |sheet| {
        let bones = json!({"root": {"at": [0, 0]}, "elbow": {"at": [0, 16], "of": "root"}});
        let part = json!({"name": "a", "drawing": "white", "at": [0, 16], "scale": [1, 4],
            "bones": ["root", "elbow"]});
        puppet(sheet, 32, bones, json!([part]))
    };
    let puppets = [
        ("quarters", one("pixels", "quarters")),
        ("smooth", one("smooth", "quarters")),
        ("white", one("pixels", "white")),
        ("dot", one("pixels", "dot")),
        ("red_over_white", two("pixels", "white", "red")),
        ("white_over_red", two("pixels", "red", "white")),
        ("smooth_red_over_white", two("smooth", "white", "red")),
        ("arm", arm("pixels")),
        ("smooth_arm", arm("smooth")),
    ];
    Art {
        sheets: [("pixels", false), ("smooth", true)]
            .map(|(name, smooth)| (name.to_string(), sheet(smooth, relief)))
            .into(),
        puppets: puppets.map(|(name, puppet)| (name.to_string(), puppet)).into(),
        blends: vec![Blend::Over],
        ..Art::default()
    }
}

fn item(position: [f32; 3], side: f32) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 0, shape: Shape::Box, position, rotation, size: [side; 3], color: [1.0; 3] }
}

/// `side` metres tall.
fn placed(name: &str, position: [f32; 3], side: f32) -> PlacedPuppet {
    let actor = Actor { name: name.to_string(), flipped: false, turn: [].into() };
    let paint = Paint::default();
    PlacedPuppet { actor, animation: None, item: item(position, side), paint }
}

fn frame(puppets: Vec<PlacedPuppet>) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
    Frame { puppets, ..Frame::new(camera, [0.0, 0.0, 1.0]) }
}

fn renderer() -> Renderer {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art_with(None)).unwrap();
    renderer
}

fn draw(frame: &Frame) -> Image {
    renderer().render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

/// How many pixels are not the background.
fn drawn(image: &Image) -> usize {
    image.rgba.as_chunks::<4>().0.iter().filter(|it| it[..3] != BLUE).count()
}

#[test]
fn a_puppet_of_one_part_is_the_same_as_a_sprite() {
    for (name, sheet) in [("quarters", "pixels"), ("smooth", "smooth")] {
        for flipped in [false, true] {
            let (position, side) = ([0.25, -0.5, 0.0], 2.0);
            let mut puppet = placed(name, position, side);
            puppet.actor.flipped = flipped;
            let (sheet, animation) = (sheet.to_string(), "quarters".to_string());
            let sprite = Sprite { sheet, animation, start: 0, flipped };
            let sprite = PlacedSprite {
                sprite,
                item: item(position, side),
                paint: Paint::default(),
                blocks_light: false,
            };
            let sprite = draw(&Frame { sprites: vec![sprite], ..frame(vec![]) });
            let puppet = draw(&frame(vec![puppet]));
            assert!(drawn(&puppet) > 700);
            let far = puppet.rgba.iter().zip(&sprite.rgba).filter(|(a, b)| a.abs_diff(**b) > 1);
            assert_eq!(far.count(), 0, "{name}, flipped: {flipped}");
        }
    }
}

#[test]
fn the_last_part_is_in_front_near_and_far() {
    let red = [255, 0, 0];
    for (name, color) in
        [("red_over_white", red), ("white_over_red", [255; 3]), ("smooth_red_over_white", red)]
    {
        assert_eq!(
            pixel(&draw(&frame(vec![placed(name, [0.0; 3], 2.0)])), 32, 32),
            color,
            "{name}"
        );
        for distance in [1.0, 30.0, 900.0] {
            let projection = Projection::Perspective { fov_degrees: 60.0 };
            let camera = Camera { position: [0.0, 0.0, distance], target: [0.0; 3], projection };
            let puppet = placed(name, [0.0; 3], distance);
            let image = draw(&Frame { camera, ..frame(vec![puppet]) });
            let wrong = (12..52).flat_map(|y| (12..52).map(move |x| (x, y)));
            let wrong = wrong.filter(|(x, y)| pixel(&image, *x, *y) != color).count();
            assert_eq!(wrong, 0, "{name} at {distance} metres");
        }
    }
}

#[test]
fn a_part_bends_at_its_joints_without_holes() {
    for name in ["arm", "smooth_arm"] {
        // A metre to each side of the joint, which is in the middle of the picture.
        let mut arm = placed(name, [0.0; 3], 2.0);
        let straight = draw(&frame(vec![arm.clone()]));
        arm.actor.turn = [("elbow".to_string(), 90.0)].into();
        let bent = draw(&frame(vec![arm.clone()]));
        assert_eq!(pixel(&straight, 32, 20), [255; 3], "{name}: up");
        assert_eq!(pixel(&straight, 20, 32), BLUE, "{name}: nothing to the left");
        assert_eq!(pixel(&bent, 32, 20), BLUE, "{name}: nothing up");
        assert_eq!(pixel(&bent, 20, 32), [255; 3], "{name}: to the left");
        for x in 18..32 {
            assert_eq!(pixel(&bent, x, 32), [255; 3], "{name}: hole at {x}");
        }
        for y in 32..46 {
            assert_eq!(pixel(&bent, 32, y), [255; 3], "{name}: hole at {y} down");
        }
        arm.actor.flipped = true;
        let flipped = draw(&frame(vec![arm]));
        assert_eq!(pixel(&flipped, 43, 32), [255; 3], "{name}: to the right in a mirror");
    }
}

#[test]
fn an_animation_turns_its_bones_and_changes_its_drawings() {
    let animation: ModelAnimation =
        serde_json::from_value(json!({"name": "wave", "fade": 0})).unwrap();
    let puppet = PlacedPuppet { animation: Some(animation), ..placed("dot", [0.0; 3], 2.0) };
    let at = |tick| draw(&Frame { tick, ..frame(vec![puppet.clone()]) });
    // The dot is a quarter of the side of the cell, at its top left.
    let dot = at(0);
    assert_eq!((pixel(&dot, 18, 18), drawn(&dot)), ([0, 255, 0], 64));
    // Turned around the feet, the white square goes to the left of them.
    let white = at(5);
    assert_eq!((pixel(&white, 10, 48), pixel(&white, 40, 40)), ([255; 3], BLUE));
    assert!(drawn(&white) > 700);
}

#[test]
fn a_puppet_goes_in_its_layer_and_with_its_opacity() {
    let white = placed("white", [0.0; 3], 2.0);
    let red = |z, paint| PlacedPuppet { paint, ..placed("red_over_white", [0.0, 0.0, z], 2.0) };
    let none = Paint::default();
    let seen = |red| pixel(&draw(&frame(vec![red, white.clone()])), 32, 32);
    assert_eq!(seen(red(1.0, none)), [255, 0, 0], "nearer");
    assert_eq!(seen(red(-1.0, none)), [255; 3], "farther");
    assert_eq!(seen(red(-1.0, Paint { layer: 1, ..none })), [255, 0, 0], "in a layer over it");
    assert_eq!(seen(red(1.0, Paint { layer: -1, ..none })), [255; 3], "in a layer under it");
    let [red_light, green, blue] = seen(red(1.0, Paint { opacity: 0.5, ..none }));
    assert!(red_light == 255 && green == blue && (130..240).contains(&green), "{green}");
}

#[test]
fn a_puppet_has_a_shadow_with_its_holes() {
    let shade = |name: &str, opacity, x| {
        let sun = Sun {
            direction: [1.0, 0.0, 1.0],
            color: [1.0; 3],
            ambient: [0.0; 3],
            shadows: true,
            ..Sun::default()
        };
        // The wall has its shadow a metre and a half to the left.
        let mut puppet = placed(name, [0.75, 0.0, 1.0], 1.0);
        puppet.paint.opacity = opacity;
        let wall = Item { size: [6.0, 6.0, 0.1], ..item([0.0, 0.0, -0.5], 1.0) };
        let look = Some(Look::default());
        let image = draw(&Frame { sun, items: vec![wall], look, ..frame(vec![puppet]) });
        // Its shadow goes from 12 to 28.
        pixel(&image, x, 36)[0]
    };
    let lit = shade("quarters", 1.0, 4);
    assert!(lit > 100, "{lit}");
    for (name, opacity, x, has_shadow) in [
        ("white", 1.0, 16, true),
        ("quarters", 1.0, 24, true),
        ("quarters", 1.0, 16, false),
        ("smooth", 1.0, 24, true),
        ("smooth", 1.0, 16, false),
        ("white", 0.3, 16, false),
    ] {
        let light = shade(name, opacity, x);
        assert_eq!(light < lit / 2, has_shadow, "{name} {opacity} at {x}: {light} of {lit}");
    }
}

#[test]
fn relief_turns_with_its_bone_and_in_a_mirror() {
    // It looks to the right of the drawing, and the sun is there.
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art_with(Some([230, 128, 200]))).unwrap();
    let light = |turn: f32, flipped, direction| {
        let mut puppet = placed("white", [0.0; 3], 2.0);
        puppet.actor.flipped = flipped;
        // Around its feet: it is then above, to the left or below them.
        puppet.actor.turn = [("root".to_string(), turn)].into();
        let sun =
            Sun { direction, color: [0.8; 3], ambient: [0.1; 3], shadows: false, ..Sun::default() };
        let image = renderer.render(&Frame { sun, ..frame(vec![puppet]) }, SIDE, SIDE).unwrap();
        let place = if turn == 90.0 { (24, 48) } else { (32, 32) };
        pixel(&image, place.0, place.1)[0]
    };
    let (right, left, up) = ([1.0, 0.0, 0.5], [-1.0, 0.0, 0.5], [0.0, 1.0, 0.5]);
    assert!(light(0.0, false, right) > light(0.0, false, left) + 50);
    assert!(light(0.0, true, left) > light(0.0, true, right) + 50);
    assert!(light(90.0, false, up) > light(90.0, false, right) + 50);
}

#[test]
fn the_name_of_no_puppet_is_drawn_as_its_shape() {
    let image = draw(&frame(vec![placed("nobody", [0.0; 3], 2.0)]));
    assert_eq!(drawn(&image), 32 * 32);
}

#[test]
fn a_puppet_that_moves_is_as_sharp_as_a_still_one() {
    let renderer = renderer();
    let at = |step: u16| {
        let mut arm = placed("arm", [f32::from(step) * 0.05 - 0.5, 0.0, 0.0], 3.0);
        arm.item.id = 7;
        arm.actor.turn = [("elbow".to_string(), f32::from(step) * 4.0)].into();
        let sun = Sun { color: [0.0; 3], ambient: [1.0; 3], ..Sun::default() };
        let look = Some(Look { contact_shade: false, ..Look::default() });
        let quality = Quality { steady: true, ..Quality::default() };
        Frame { sun, look, quality, ..frame(vec![arm]) }
    };
    let difference = |a: &Image, b: &Image| {
        let sum: f64 = a.rgba.iter().zip(&b.rgba).map(|(a, b)| f64::from(a.abs_diff(*b))).sum();
        sum / a.rgba.len() as f64
    };
    let last = (0..20).map(|step| renderer.render_next(&at(step), SIDE, SIDE).unwrap()).last();
    let alone = renderer.render(&at(19), SIDE, SIDE).unwrap();
    let before = renderer.render(&at(18), SIDE, SIDE).unwrap();
    let lag = difference(&last.unwrap(), &alone);
    assert!(lag * 2.0 < difference(&before, &alone), "{lag}");
}

#[test]
fn a_puppet_is_dark_in_the_shadow_of_a_flat_level() {
    let lamp = Lamp { color: [30.0; 3], flat_shadows: true, ..Lamp::default() };
    let lamp = PlacedLamp { lamp, item: item([-1.8, 0.0, 0.5], 0.01) };
    let sun = Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() };
    let (sheet, animation) = ("pixels".to_string(), "white".to_string());
    let wall = PlacedSprite {
        sprite: Sprite { sheet, animation, start: 0, flipped: false },
        item: item([-0.8, 0.0, 0.0], 0.8),
        paint: Paint::default(),
        blocks_light: false,
    };
    for name in ["white", "smooth_red_over_white"] {
        let mut art = art_with(None);
        art.sheets.values_mut().for_each(|it| it.sheet.lit = true);
        let mut renderer = Renderer::new().unwrap();
        renderer.load(&art).unwrap();
        let light = |blocks_light| {
            let wall = PlacedSprite { blocks_light, ..wall.clone() };
            let (lamps, sprites) = (vec![lamp.clone()], vec![wall]);
            let puppet = placed(name, [0.9, 0.0, 0.0], 0.8);
            let frame = Frame { sun: sun.clone(), lamps, sprites, ..frame(vec![puppet]) };
            pixel(&renderer.render(&frame, SIDE, SIDE).unwrap(), 46, SIDE / 2)[0]
        };
        assert!(light(false) > 60, "{name} in the light: {}", light(false));
        assert_eq!(light(true), 0, "{name} in the shadow");
    }
}
