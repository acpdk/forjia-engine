//! The shadows of a flat level. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use forja_render::{
    Art, Frame, Image, Item, PlacedLamp, PlacedMap, PlacedSprite, Renderer, SheetArt,
};
use forja_schema::{
    Animation, Camera, Dig, Lamp, Paint, Pixels, Projection, Shape, Sheet, Sprite, Sun,
    TileChanges, TileMap,
};

/// Pixels of a side of the picture, which shows 8 metres.
const SIDE: u32 = 128;
const LAMP: [f32; 3] = [-2.0, 0.0, 0.0];

/// White, of 8 x 8 pixels, opaque where `is_opaque` says.
fn sheet(lit: bool, is_opaque: impl Fn(usize) -> bool) -> SheetArt {
    let rgba = (0..64).flat_map(|it| [255, 255, 255, if is_opaque(it % 8) { 255 } else { 0 }]);
    let still = Animation { cells: vec![0], ticks: 10, once: false };
    SheetArt {
        sheet: Sheet {
            image: "a.png".to_string(),
            relief: None,
            smooth: false,
            thick: false,
            volume: 0.0,
            lit,
            cell: [8, 8],
            animations: [("still".to_string(), still)].into(),
        },
        image: Texture { width: 8, height: 8, rgba: rgba.collect() },
        relief: None,
    }
}

fn steps() -> TileMap {
    TileMap {
        platforms: String::new(),
        rim: None,
        sheet: "full".to_string(),
        legend: [("#".to_string(), "still".to_string())].into(),
        rows: vec!["#.".to_string(), "##".to_string()],
    }
}

fn renderer(pixels: Option<Pixels>) -> Renderer {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art(pixels)).unwrap();
    renderer
}

fn art(pixels: Option<Pixels>) -> Art {
    let sheets = [
        ("full", sheet(true, |_| true)),
        ("left", sheet(true, |x| x < 4)),
        ("plain", sheet(false, |_| true)),
    ];
    Art {
        sheets: sheets.map(|(name, it)| (name.to_string(), it)).into(),
        maps: [("steps".to_string(), steps())].into(),
        pixels,
        ..Art::default()
    }
}

fn item(position: [f32; 3], side: f32) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    let size = [side, side, 0.1];
    Item { id: 0, shape: Shape::Box, position, rotation, size, color: [1.0; 3] }
}

fn sprite(sheet: &str, position: [f32; 3], side: f32, blocks_light: bool) -> PlacedSprite {
    let (sheet, animation) = (sheet.to_string(), "still".to_string());
    let sprite = Sprite { sheet, animation, start: 0, flipped: false };
    PlacedSprite { sprite, item: item(position, side), paint: Paint::default(), blocks_light }
}

/// A white wall that only a lamp lights, from its left, and what is before it.
fn frame(before: Vec<PlacedSprite>) -> Frame {
    let projection = Projection::Orthographic { height: 8.0 };
    let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
    let mut sprites = vec![sprite("full", [0.0, 0.0, -1.0], 8.0, false)];
    sprites.extend(before);
    let lamp = Lamp { color: [4.0; 3], reach: 20.0, flat_shadows: true, ..Lamp::default() };
    Frame {
        sprites,
        lamps: vec![PlacedLamp { lamp, item: item(LAMP, 0.1) }],
        sun: Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() },
        ..Frame::new(camera, [0.0; 3])
    }
}

fn green(image: &Image, [x, y]: [f32; 2]) -> u8 {
    let place = |metres: f32| ((metres + 4.0) * SIDE as f32 / 8.0) as u32;
    image.rgba[((place(-y) * SIDE + place(x)) * 4 + 1) as usize]
}

fn draw(frame: &Frame) -> Image {
    renderer(None).render(frame, SIDE, SIDE).unwrap()
}

/// Whether each place has the light that it would have with nothing before the lamp. Places in half
/// light are a mistake.
fn are_lit(frame: &Frame, places: &[[f32; 2]]) -> Vec<bool> {
    let mut open = frame.clone();
    open.lamps.iter_mut().for_each(|it| it.lamp.flat_shadows = false);
    let (open, image) = (draw(&open), draw(frame));
    let is_lit = |at: &[f32; 2]| {
        let (light, all) = (green(&image, *at), green(&open, *at));
        assert!(all > 60, "{at:?} is too dark to know");
        assert!(light == 0 || light.abs_diff(all) <= 1, "{at:?}: {light} of {all}");
        light > 0
    };
    places.iter().map(is_lit).collect()
}

#[test]
fn a_drawing_stops_the_light_of_a_lamp_and_is_lit_itself() {
    let places = [[0.0, 0.0], [2.0, 0.0], [3.5, 0.9], [3.5, 2.5], [2.0, -2.5], [-3.5, 0.0]];
    let mut frame = frame(vec![sprite("full", [0.0; 3], 1.0, true)]);
    let expected = [true, false, false, true, true, true];
    assert_eq!(are_lit(&frame, &places), expected);
    let pixels = Pixels { width: SIDE, height: SIDE, palette: Vec::new() };
    let small = renderer(Some(pixels)).render(&frame, SIDE, SIDE).unwrap();
    assert!(small.rgba == draw(&frame).rgba, "pixel art has the same shadows");
    frame.sprites[1].item.position[2] = 3.0;
    assert_eq!(are_lit(&frame, &places), expected, "whatever its z");
}

#[test]
fn only_what_is_opaque_and_blocks_light_stops_it() {
    let mut frame = frame(vec![sprite("left", [0.0; 3], 2.0, true)]);
    frame.lamps[0].item.position = [-0.5, -3.0, 0.0];
    let above = [[-0.5, 3.0], [2.5, 3.0]];
    assert_eq!(are_lit(&frame, &above), [false, true]);
    frame.sprites[1].sprite.flipped = true;
    assert_eq!(are_lit(&frame, &above), [true, false]);
    frame.sprites[1].sprite.flipped = false;
    // Half a turn puts its opaque half at the right.
    frame.sprites[1].item.rotation = [0.0, 0.0, 1.0, 0.0];
    assert_eq!(are_lit(&frame, &above), [true, false]);
    frame.sprites[1].item.rotation = [0.0, 0.0, 0.0, 1.0];
    frame.sprites[1].paint.opacity = 0.4;
    assert_eq!(are_lit(&frame, &above), [true, true], "it is hardly seen");
    frame.sprites[1].paint = Paint::default();
    frame.sprites[1].blocks_light = false;
    assert_eq!(are_lit(&frame, &above), [true, true]);
}

#[test]
fn the_tiles_of_a_map_stop_the_light_and_its_holes_do_not() {
    // Tiles of one metre around the middle; the one at the top right is empty.
    let mut frame = frame(Vec::new());
    frame.maps = vec![PlacedMap {
        changes: Default::default(),
        map: "steps".to_string(),
        item: item([0.0; 3], 2.0),
        paint: Paint::default(),
        blocks_light: true,
    }];
    frame.lamps[0].item.position = [3.0, 0.5, 0.0];
    let places = [[0.5, 0.5], [-3.0, 0.5], [-3.0, -0.4], [-3.0, 3.0], [2.0, -2.5]];
    assert_eq!(are_lit(&frame, &places), [true, false, false, true, true]);
    // A lamp in the ground lights out of it.
    frame.lamps[0].item.position = [-0.5, -0.5, 0.0];
    assert_eq!(are_lit(&frame, &[[-3.0, -0.5], [0.0, -3.0]]), [true, true]);
}

#[test]
fn the_light_goes_through_what_was_dug_and_no_further() {
    let mut frame = frame(Vec::new());
    let mut changes = TileChanges::default();
    let map = steps();
    // A tunnel through the two tiles below, 0.4 metres high.
    let tunnel = Dig::Line { from: [-1.0, 1.5], to: [3.0, 1.5], radius: 0.2 };
    changes.dig(("steps", &map), [1.0, 1.0], &tunnel);
    frame.maps = vec![PlacedMap {
        changes,
        map: "steps".to_string(),
        item: item([0.0; 3], 2.0),
        paint: Paint::default(),
        blocks_light: true,
    }];
    frame.lamps[0].item.position = [3.0, -0.5, 0.0];
    let places = [[0.0, -0.5], [-3.0, -0.5], [-3.0, -0.65], [-3.0, 0.1], [-3.0, -1.1]];
    assert_eq!(are_lit(&frame, &places), [true, true, true, false, false]);
}

#[test]
fn the_edge_of_a_shadow_is_softer_the_farther_it_is_from_what_casts_it() {
    let mut frame = frame(vec![sprite("full", [-0.5, -2.0, 0.0], 4.0, true)]);
    frame.lamps[0].item.position = [-3.5, 0.0, 0.0];
    let half = |frame: &Frame, x: f32| {
        let mut open = frame.clone();
        open.lamps[0].lamp.flat_shadows = false;
        let (image, open) = (draw(frame), draw(&open));
        let row = |y: u32| [x, 3.97 - y as f32 / 16.0];
        let shares = (0..SIDE)
            .map(|y| f32::from(green(&image, row(y))) / f32::from(green(&open, row(y))).max(1.0));
        shares.filter(|it| (0.1..0.95).contains(it)).count()
    };
    assert_eq!([half(&frame, 1.7), half(&frame, 3.9)], [0, 0], "sharp");
    frame.lamps[0].lamp.softness = 1.0;
    let (near, far) = (half(&frame, 1.7), half(&frame, 3.9));
    assert!(near >= 2 && far > near + 4, "{near} {far}");
}

#[test]
fn a_soft_shadow_has_no_line_of_light_where_near_things_hide_the_start_of_far_ones() {
    // Seen from the lamp, each one starts well behind the one before.
    let steps = [([-1.0, -0.8, 0.0], 1.2), ([0.6, 0.5, 0.0], 1.6), ([1.7, -1.4, 0.0], 2.0)];
    let before = steps.map(|(place, side)| sprite("full", place, side, true));
    let mut frame = frame(before.to_vec());
    frame.lamps[0].item.position = [-3.5, 0.0, 0.0];
    frame.lamps[0].lamp.softness = 1.0;
    let image = draw(&frame);
    // From where the first one hides the whole lamp to where the edge of the last one begins.
    let behind = (30..115).map(|y| green(&image, [3.7, 3.97 - y as f32 / 16.0]));
    assert_eq!(behind.max(), Some(0));
}

#[test]
fn a_soft_shadow_leaves_all_of_an_opening_in_the_light() {
    // Seen from the middle, the walls are out of the lamp, but not so far that nobody looks at them.
    let walls = [2.5, -2.5].map(|y| sprite("full", [0.0, y, 0.0], 3.0, true));
    let mut frame = frame(walls.to_vec());
    frame.lamps[0].item.position = [-3.5, 0.0, 0.0];
    frame.lamps[0].lamp.softness = 1.0;
    let places: Vec<_> = (-17..=17).map(|y| [3.7, y as f32 / 16.0]).collect();
    assert_eq!(are_lit(&frame, &places), vec![true; places.len()]);
}

#[test]
fn a_lit_sheet_receives_light_and_another_keeps_its_colours() {
    let mut frame = frame(vec![sprite("plain", [2.0, 0.0, 0.0], 1.0, false)]);
    frame.lamps[0].lamp.color = [0.5; 3];
    let image = draw(&frame);
    assert_eq!(green(&image, [2.0, 0.0]), 255);
    let [near, far] = [[-1.0, 0.0], [3.5, 3.5]].map(|it| green(&image, it));
    assert!(near > far + 40, "{near} {far}");
    frame.lamps.clear();
    assert_eq!(green(&draw(&frame), [-1.0, 0.0]), 0, "without any light");
    frame.sun = Sun::default();
    assert_eq!(green(&draw(&frame), [-1.0, 0.0]), 255, "the sun of a scene without one");
}

#[test]
fn no_line_of_light_goes_between_two_drawings_that_touch_in_the_eyes_of_the_lamp() {
    // One near the lamp hides what is above its height, and one far from it what is below.
    let near = sprite("full", [0.0, 1.0, 0.0], 2.0, true);
    let far = sprite("full", [2.0, -1.0, 0.0], 2.0, true);
    let mut frame = frame(vec![near, far]);
    for softness in [0.1, 0.25, 0.5] {
        frame.lamps[0].lamp.softness = softness;
        let image = draw(&frame);
        for step in -8_i16..=8 {
            let at = [3.6, f32::from(step) / 16.0];
            assert!(green(&image, at) <= 2, "{at:?}: {} with {softness}", green(&image, at));
        }
    }
}

#[test]
fn a_drawing_with_volume_is_as_light_as_a_lit_one_and_more_where_it_turns_to_the_light() {
    // Its columns look to the front, to the left and to the right.
    let art = |volume| {
        let lit = sheet(volume == 0.0, |_| true);
        let looks = |x| match x {
            0..4 => [128, 128, 255, 255],
            4 | 5 => [38, 128, 218, 255],
            _ => [218, 128, 218, 255],
        };
        let rgba = (0..64).flat_map(|it| looks(it % 8)).collect();
        let relief = (volume > 0.0).then_some(Texture { width: 8, height: 8, rgba });
        let sheet = SheetArt { sheet: Sheet { volume, ..lit.sheet }, relief, ..lit };
        Art { sheets: [("full".to_string(), sheet)].into(), ..Art::default() }
    };
    let draw = |volume, frame: &Frame| {
        let mut renderer = Renderer::new().unwrap();
        renderer.load(&art(volume)).unwrap();
        let image = renderer.render(frame, SIDE, SIDE).unwrap();
        [-2.0, 1.0, 3.0].map(|x| green(&image, [x, -2.0]))
    };
    let mut frame = frame(Vec::new());
    frame.lamps[0].lamp.color = [1.5; 3];
    let from_the_lamp = |frame: &Frame| {
        let (even, raised) = (draw(0.0, frame), draw(1.0, frame));
        assert!(even[0].abs_diff(raised[0]) <= 2, "the front: {even:?} {raised:?}");
        assert!(raised[1] > even[1] + 10 && raised[2] < even[2] / 2, "{even:?} {raised:?}");
    };
    from_the_lamp(&frame);
    // Also at the depth of the drawing, where nothing that looks to the front would have light.
    frame.lamps[0].item.position[2] = -1.0;
    from_the_lamp(&frame);
    frame.lamps.clear();
    frame.sun = Sun { direction: [-1.0, 0.0, 0.5], color: [0.3; 3], ..frame.sun };
    from_the_lamp(&frame);
}

#[test]
fn a_drawing_with_thickness_and_volume_keeps_its_relief() {
    // The left half looks to the left, away from the lamp, and the right one to the front.
    let lit = sheet(false, |_| true);
    let looks = |x| if x < 4 { [38, 128, 218, 255] } else { [128, 128, 255, 255] };
    let rgba = (0..64).flat_map(|it| looks(it % 8)).collect();
    let relief = Some(Texture { width: 8, height: 8, rgba });
    let sheet = Sheet { volume: 1.0, thick: true, ..lit.sheet };
    let sheets = [("full".to_string(), SheetArt { sheet, relief, ..lit })].into();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { sheets, ..Art::default() }).unwrap();
    let mut frame = frame(Vec::new());
    frame.sprites[0].item.size = [8.0, 8.0, 0.2];
    frame.lamps[0].lamp.color = [1.0; 3];
    frame.lamps[0].item.position = [0.0, 0.0, 1.0];
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    let [left, right] = [-1.0, 1.0].map(|x| green(&image, [x, 0.0]));
    assert!(left < right.saturating_sub(15), "{left} {right}");
}

#[test]
fn a_piece_that_was_cut_off_stops_the_light_where_it_is() {
    let mut frame = frame(Vec::new());
    let map = TileMap { rows: ["...", ".#.", "...", "###"].map(str::to_string).into(), ..steps() };
    let mut changes = TileChanges::default();
    let hole = Dig::Ball { middle: [1.5, 1.0], radius: 0.2 };
    changes.dig(("steps", &map), [1.0, 1.0], &hole);
    let pieces = changes.take_loose(("steps", &map), [1.0, 1.0], &hole);
    let mut art = art(None);
    art.maps.insert("steps".to_string(), map);
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    // It fell on the right, one metre wide around x = 1.
    frame.maps = vec![PlacedMap {
        changes: pieces[0].clone(),
        map: "steps".to_string(),
        item: item([1.0, 0.0, 0.0], 1.0),
        paint: Paint::default(),
        blocks_light: true,
    }];
    let image = renderer.render(&frame, SIDE, SIDE).unwrap();
    let light = |at| green(&image, at);
    assert_eq!([light([3.5, 0.0]), light([3.0, -0.5])], [0, 0], "behind it");
    assert!(light([3.5, 2.5]) > 60 && light([0.0, 0.0]) > 60, "beside it and before it");
}
