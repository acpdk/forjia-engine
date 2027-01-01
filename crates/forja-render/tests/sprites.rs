//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use forja_render::{Art, Frame, Image, Item, PlacedMap, PlacedSprite, Renderer, SheetArt};
use forja_schema::{
    Animation, Camera, Dig, Paint, Pixels, Projection, Rim, Shape, Sheet, Sprite, TileChanges,
    TileMap,
};
use glam::{Quat, Vec3};

const RED: [u8; 3] = [200, 0, 0];
const GREEN: [u8; 3] = [0, 100, 0];
const GREY: [u8; 3] = [90, 90, 90];
const WHITE: [u8; 3] = [255; 3];
const BLUE: [u8; 3] = [0, 0, 255];
const BLACK: [u8; 3] = [0; 3];
/// The small picture: one metre is 8 pixels.
const SIDE: u32 = 32;

/// Two cells of 2 x 2 pixels. The first has a colour in each corner, and nothing at the bottom
/// left; the second is white.
fn sheet(relief: Option<[u8; 3]>) -> SheetArt {
    let clear = [255, 255, 255, 127];
    let solid = |[r, g, b]: [u8; 3]| [r, g, b, 255];
    let white = solid(WHITE);
    let rows = [solid(RED), solid(GREEN), white, white, clear, solid(GREY), white, white];
    let texture = |rgba| Texture { width: 4, height: 2, rgba };
    let animation = |cells: &[u32]| Animation { cells: cells.to_vec(), ticks: 10, once: false };
    let animations = [("blink", animation(&[0, 1])), ("still", animation(&[0]))];
    SheetArt {
        sheet: Sheet {
            image: "a.png".to_string(),
            relief: None,
            smooth: false,
            thick: false,
            volume: 0.0,
            lit: false,
            cell: [2, 2],
            animations: animations.map(|(name, it)| (name.to_string(), it)).into(),
        },
        image: texture(rows.concat()),
        relief: relief.map(|it| texture(solid(it).repeat(8))),
    }
}

fn art(palette: &[&str]) -> Art {
    let palette = palette.iter().map(ToString::to_string).collect();
    let map = TileMap {
        platforms: String::new(),
        rim: None,
        sheet: "a".to_string(),
        legend: [("#".to_string(), "still".to_string()), ("b".to_string(), "blink".to_string())]
            .into(),
        rows: vec!["#.".to_string(), " b".to_string()],
    };
    Art {
        sheets: [("a".to_string(), sheet(None))].into(),
        maps: [("m".to_string(), map)].into(),
        pixels: Some(Pixels { width: SIDE, height: SIDE, palette }),
        ..Art::default()
    }
}

fn item(position: [f32; 3], side: f32) -> Item {
    let rotation = Quat::IDENTITY.to_array();
    Item { id: 0, shape: Shape::Box, position, rotation, size: [side; 3], color: [1.0; 3] }
}

fn sprite(position: [f32; 3], animation: &str) -> PlacedSprite {
    let sprite = Sprite {
        sheet: "a".to_string(),
        animation: animation.to_string(),
        start: 0,
        flipped: false,
    };
    // As many pixels as its cell.
    PlacedSprite {
        sprite,
        item: item(position, 0.25),
        paint: Default::default(),
        blocks_light: false,
    }
}

/// A blue picture seen from `x`, `y`.
fn frame(x: f32, y: f32) -> Frame {
    let projection = Projection::Orthographic { height: 4.0 };
    let camera = Camera { position: [x, y, 5.0], target: [x, y, 0.0], projection };
    Frame::new(camera, [0.0, 0.0, 1.0])
}

fn draw(art: &Art, frame: &Frame, width: u32, height: u32) -> Image {
    let mut renderer = Renderer::new().unwrap();
    renderer.load(art).unwrap();
    renderer.render(frame, width, height).unwrap()
}

fn small(art: &Art, frame: &Frame) -> Image {
    draw(art, frame, SIDE, SIDE)
}

fn pixel(image: &Image, x: u32, y: u32) -> [u8; 3] {
    let start = ((y * image.width + x) * 4) as usize;
    image.rgba[start..start + 3].try_into().unwrap()
}

/// The square of 2 x 2 pixels at `x`, `y`.
fn square(image: &Image, x: u32, y: u32) -> [[u8; 3]; 4] {
    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(right, down)| pixel(image, x + right, y + down))
}

/// What has another colour than the background, with the first pixel that has it.
fn find(image: &Image) -> (u32, u32, usize) {
    let places = (0..image.height).flat_map(|y| (0..image.width).map(move |x| (x, y)));
    let drawn: Vec<_> = places.filter(|(x, y)| pixel(image, *x, *y) != BLUE).collect();
    (drawn[0].0, drawn[0].1, drawn.len())
}

#[test]
fn a_sprite_shows_its_exact_pixels_and_what_is_behind_its_holes() {
    let mut frame = frame(0.0, 0.0);
    frame.sprites = vec![sprite([0.125, -0.125, 0.0], "still")];
    let image = small(&art(&[]), &frame);
    assert_eq!(square(&image, 16, 16), [RED, GREEN, BLUE, GREY]);
    assert_eq!(find(&image), (16, 16, 3));

    frame.sprites[0].sprite.flipped = true;
    assert_eq!(square(&small(&art(&[]), &frame), 16, 16), [GREEN, RED, GREY, BLUE]);
    frame.sprites[0].item.rotation = Quat::from_rotation_y(std::f32::consts::PI).to_array();
    frame.sprites[0].sprite.flipped = false;
    let behind = small(&art(&[]), &frame);
    assert_eq!(square(&behind, 16, 16), [GREEN, RED, GREY, BLUE], "seen from behind");
}

#[test]
fn a_place_between_two_pixels_of_a_sheet_is_always_of_the_one_after_it() {
    let art = art(&[]);
    let mut frame = frame(0.0, 0.0);
    // Three pixels wide and high for a cell of two: the middle ones fall right between two of them.
    let mut large = sprite([0.1875, -0.1875, 0.0], "still");
    large.item = item([0.1875, -0.1875, 0.0], 0.375);
    frame.sprites = vec![large];
    let row = |image: &Image, y| [16, 17, 18].map(|x| pixel(image, x, y));
    let image = small(&art, &frame);
    let rows = [16, 17, 18].map(|y| row(&image, y));
    assert_eq!(rows, [[RED, GREEN, GREEN], [BLUE, GREY, GREY], [BLUE, GREY, GREY]]);

    frame.sprites[0].sprite.flipped = true;
    assert_eq!(row(&small(&art, &frame), 16), [GREEN, GREEN, RED], "flipped");
}

#[test]
fn a_sprite_always_takes_whole_pixels_and_does_not_shake_when_the_camera_moves() {
    let art = art(&[]);
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    let mut distances = std::collections::BTreeSet::new();
    for step in 0..40_u8 {
        let x = f32::from(step) * 0.023;
        let mut frame = frame(x, -x);
        // The first one falls right between two pixels when the camera is at 0.
        let places = [[0.0625, 0.0, 0.0], [1.03, 0.77, 0.0]];
        frame.sprites = places.map(|place| sprite(place, "still")).into();
        let image = renderer.render(&frame, SIDE, SIDE).unwrap();
        let reds = (0..SIDE * SIDE).map(|it| (it % SIDE, it / SIDE));
        let reds: Vec<_> = reds.filter(|(x, y)| pixel(&image, *x, *y) == RED).collect();
        assert_eq!(reds.len(), 2, "step {step}");
        for (x, y) in &reds {
            assert_eq!(square(&image, *x, *y), [RED, GREEN, BLUE, GREY], "step {step}");
        }
        distances.insert((reds[0].0 - reds[1].0, reds[1].1 - reds[0].1));
    }
    assert_eq!(distances.len(), 1, "{distances:?}");
}

#[test]
fn each_pixel_grows_to_a_square_with_bars_around() {
    let mut frame = frame(0.0, 0.0);
    frame.sprites = vec![sprite([0.125, -0.125, 0.0], "still")];
    let art = art(&[]);
    let small = small(&art, &frame);
    let large = draw(&art, &frame, 110, 100);
    // 3 times larger, 7 and 2 pixels from the corner.
    for (x, y) in (0..large.height).flat_map(|y| (0..large.width).map(move |x| (x, y))) {
        let inside = |at: u32, start: u32| at.checked_sub(start).map(|it| it / 3);
        let expected = match (inside(x, 7), inside(y, 2)) {
            (Some(x), Some(y)) if x < SIDE && y < SIDE => pixel(&small, x, y),
            _ => BLACK,
        };
        assert_eq!(pixel(&large, x, y), expected, "{x} {y}");
    }
    let cut = draw(&art, &frame, 20, 20);
    assert_eq!(square(&cut, 10, 10), [RED, GREEN, BLUE, GREY], "a smaller window shows the middle");
}

#[test]
fn an_animation_follows_the_tick() {
    let mut frame = frame(0.0, 0.0);
    frame.sprites = vec![sprite([0.125, -0.125, 0.0], "blink")];
    frame.sprites[0].sprite.start = 5;
    for (tick, expected) in [(0, RED), (14, RED), (15, WHITE), (24, WHITE), (25, RED)] {
        frame.tick = tick;
        assert_eq!(pixel(&small(&art(&[]), &frame), 16, 16), expected, "tick {tick}");
    }
}

#[test]
fn a_map_draws_each_tile_in_its_place() {
    let mut frame = frame(0.0, 0.0);
    frame.maps = vec![PlacedMap {
        map: "m".to_string(),
        changes: TileChanges::default(),
        item: item([0.0; 3], 0.5),
        paint: Default::default(),
        blocks_light: false,
    }];
    let first = small(&art(&[]), &frame);
    assert_eq!(square(&first, 14, 14), [RED, GREEN, BLUE, GREY]);
    assert_eq!(square(&first, 16, 16), [RED, GREEN, BLUE, GREY]);
    assert_eq!(find(&first), (14, 14, 6), "the other two tiles are empty");
    frame.tick = 10;
    let second = small(&art(&[]), &frame);
    assert_eq!(square(&second, 14, 14), [RED, GREEN, BLUE, GREY]);
    assert_eq!(square(&second, 16, 16), [WHITE; 4]);
}

#[test]
fn the_nearest_image_hides_the_rest_and_color_multiplies_it() {
    let mut frame = frame(0.0, 0.0);
    let mut near = sprite([0.125, -0.125, 1.0], "still");
    near.item.color = [0.0, 1.0, 1.0];
    frame.sprites = vec![near, sprite([0.125, -0.125, 0.0], "blink")];
    frame.tick = 10;
    let image = small(&art(&[]), &frame);
    assert_eq!(square(&image, 16, 16), [BLACK, GREEN, WHITE, [0, 90, 90]]);
}

#[test]
fn relief_receives_the_light_of_its_side() {
    let brightness = |relief, turn: f32, is_flipped| {
        let mut art = art(&[]);
        art.sheets = [("a".to_string(), sheet(Some(relief)))].into();
        let mut frame = frame(0.0, 0.0);
        frame.tick = 10;
        frame.sprites = vec![sprite([0.125, -0.125, 0.0], "blink")];
        frame.sprites[0].sprite.flipped = is_flipped;
        frame.sprites[0].item.rotation = Quat::from_rotation_z(turn).to_array();
        pixel(&small(&art, &frame), 16, 16)[0]
    };
    // The light comes from above, a little from the right.
    let (up, down) = ([128, 255, 128], [128, 0, 128]);
    let (left, right) = ([0, 128, 128], [255, 128, 128]);
    assert!(brightness(up, 0.0, false) > brightness(down, 0.0, false));
    assert!(brightness(right, 0.0, false) > brightness(left, 0.0, false));
    assert_eq!(brightness(right, 0.0, true), brightness(left, 0.0, false));
    let turned = brightness(down, std::f32::consts::PI, false);
    assert!(turned.abs_diff(brightness(up, 0.0, false)) <= 1);
}

#[test]
fn a_palette_leaves_its_colours_and_changes_the_rest_to_the_nearest() {
    let mut frame = frame(0.0, 0.0);
    frame.sprites = vec![sprite([0.125, -0.125, 0.0], "still")];
    let palette = ["#c80000", "#5b5b5b", "#0000f0", "#208020"];
    let image = small(&art(&palette), &frame);
    let (green, blue, grey) = ([0x20, 0x80, 0x20], [0, 0, 0xf0], [0x5b; 3]);
    assert_eq!(square(&image, 16, 16), [RED, green, blue, grey]);
    // Every colour of the palette stays as it is.
    let nearly = ["#000000", "#010101", "#020202", "#fefefe", "#ffffff", "#c80000", "#c80100"];
    assert_eq!(pixel(&small(&art(&nearly), &frame), 16, 16), RED);
}

#[test]
fn what_was_not_loaded_is_drawn_as_its_shape() {
    let mut frame = frame(0.0, 0.0);
    frame.sprites = vec![sprite([-1.0, 0.0, 0.0], "none")];
    frame.maps = vec![PlacedMap {
        map: "none".to_string(),
        changes: TileChanges::default(),
        item: item([1.0, 0.0, 0.0], 0.25),
        paint: Default::default(),
        blocks_light: false,
    }];
    assert_eq!(find(&small(&art(&[]), &frame)).2, 8);
}

#[test]
fn a_sprite_also_works_without_a_small_picture_and_in_perspective() {
    let mut frame = frame(0.0, 0.0);
    frame.camera.projection = Projection::Perspective { fov_degrees: 60.0 };
    frame.sprites = vec![sprite(Vec3::ZERO.into(), "blink")];
    frame.sprites[0].item.size = [2.0; 3];
    frame.tick = 10;
    let mut art = art(&[]);
    assert_eq!(pixel(&small(&art, &frame), 16, 16), WHITE);
    art.pixels = None;
    assert_eq!(pixel(&draw(&art, &frame, 100, 60), 50, 30), WHITE);
}

/// The first cell of [`sheet`] with thickness, seen by a camera at `eye`. A metre is 8 pixels, so each of its
/// pixels takes 4 and its thickness 8.
fn thick(eye: Vec3, smooth: bool, flipped: bool, thick: bool) -> Image {
    let mut art = art(&[]);
    // Clear of what it is mixed with at its edges.
    let mut sheet = if smooth { enlarged(16) } else { sheet(None) };
    (sheet.sheet.thick, sheet.sheet.smooth) = (thick, smooth);
    art.sheets = [("a".to_string(), sheet)].into();
    let mut frame = frame(0.0, 0.0);
    frame.camera.position = eye.into();
    let mut placed = sprite([0.0; 3], "still");
    placed.item.size = [1.0; 3];
    placed.sprite.flipped = flipped;
    frame.sprites = vec![placed];
    small(&art, &frame)
}

/// [`sheet`] with each pixel as a square of `side` pixels.
fn enlarged(side: u32) -> SheetArt {
    let mut art = sheet(None);
    let small = art.image.clone();
    let (width, height) = (small.width * side, small.height * side);
    let places = (0..height).flat_map(|y| (0..width).map(move |x| (x / side, y / side)));
    let pixel = |(x, y)| {
        let start = ((y * small.width + x) * 4) as usize;
        let [red, green, blue, alpha] = small.rgba[start..start + 4].try_into().unwrap();
        [red, green, blue, if alpha < 128 { 0 } else { alpha }]
    };
    art.image = Texture { width, height, rgba: places.flat_map(pixel).collect() };
    art.sheet.cell = [2 * side; 2];
    art
}

#[test]
fn a_thick_drawing_is_the_same_from_the_front_and_has_a_side() {
    let (front, right, left) = (Vec3::Z * 5.0, Vec3::X * 5.0, Vec3::NEG_X * 5.0);
    for flipped in [false, true] {
        assert_eq!(
            thick(front, false, flipped, true).rgba,
            thick(front, false, flipped, false).rgba
        );
        assert_eq!(find_none(&thick(right, false, flipped, false)), 0, "a flat one has no side");
        for smooth in [false, true] {
            // In each quarter, 4 pixels away from its corners.
            let quarters = |image: &Image| {
                [(14, 14), (18, 14), (14, 18), (18, 18)].map(|(x, y)| pixel(image, x, y))
            };
            let [red, green, below_left, grey] = quarters(&thick(front, smooth, flipped, true));
            let front_row = if flipped {
                [green, red, grey, below_left]
            } else {
                [red, green, below_left, grey]
            };
            assert_eq!(front_row, [RED, GREEN, BLUE, GREY]);
            // Its right is green over grey, and its left red over the side of the grey one, farther.
            let (of_right, of_left) = if flipped { (left, right) } else { (right, left) };
            let side = thick(of_right, smooth, flipped, true);
            assert_eq!(quarters(&side), [GREEN, GREEN, GREY, GREY], "{smooth} {flipped}");
            let side = thick(of_left, smooth, flipped, true);
            assert_eq!(quarters(&side), [RED, RED, GREY, GREY], "{smooth} {flipped}");
        }
    }
}

/// How many pixels are not of the background.
fn find_none(image: &Image) -> usize {
    image.rgba.chunks(4).filter(|it| it[..3] != BLUE).count()
}

#[test]
fn a_thick_drawing_seen_from_above_leaves_a_shadow() {
    let light = |thick: bool| {
        let mut art = art(&[]);
        art.pixels = None;
        art.sheets.get_mut("a").unwrap().sheet.thick = thick;
        let mut frame = frame(0.0, 0.0);
        // The sun comes straight down, and a flat drawing is a line for it.
        frame.sun.direction = [0.0, 1.0, 0.0];
        frame.sun.shadows = true;
        frame.camera.position = [0.0, 1.5, 5.0];
        frame.camera.target = [0.0, -1.0, 0.0];
        let mut placed = sprite([0.0; 3], "still");
        placed.item.size = [1.0; 3];
        frame.sprites = vec![placed];
        let ground = Item { size: [4.0, 0.1, 4.0], ..item([0.0, -1.0, 0.0], 1.0) };
        frame.items = vec![ground];
        let image = draw(&art, &frame, 64, 64);
        // The ground under the front half of its thickness.
        pixel(&image, 32, 34)[0]
    };
    let (flat, thick) = (light(false), light(true));
    assert!(thick < flat - 40, "{thick} under a thick one and {flat} under a flat one");
}

type Changed<'a> = &'a [(usize, usize, char)];

#[test]
fn a_changed_tile_is_drawn_as_if_the_map_had_always_been_so() {
    let map = |rows: &[&str]| TileMap {
        sheet: "a".to_string(),
        legend: [("#".to_string(), "still".to_string()), ("o".to_string(), "blink".to_string())]
            .into(),
        rows: rows.iter().map(|it| it.to_string()).collect(),
        platforms: String::new(),
        rim: None,
    };
    let first = map(&["####", "####", "..#.", "####"]);
    let steps: [(Changed, TileMap); 4] = [
        (&[(1, 1, '.')], map(&["####", "#.##", "..#.", "####"])),
        (&[(3, 2, 'o'), (0, 0, '.')], map(&[".###", "#.##", "..#o", "####"])),
        (&[], map(&[".###", "#.##", "..#o", "####"])),
        (&[(1, 1, '#'), (3, 2, '.'), (0, 0, '#')], first.clone()),
    ];
    for smooth in [false, true] {
        let mut sheet = sheet(None);
        sheet.sheet.smooth = smooth;
        let art = |map: &TileMap| Art {
            sheets: [("a".to_string(), sheet.clone())].into(),
            maps: [("m".to_string(), map.clone())].into(),
            ..Art::default()
        };
        let placed = |x: f32, changes: &TileChanges| PlacedMap {
            map: "m".to_string(),
            changes: changes.clone(),
            blocks_light: false,
            item: item([x, 0.0, 0.0], 1.0),
            paint: Paint::default(),
        };
        let mut renderer = Renderer::new().unwrap();
        renderer.load(&art(&first)).unwrap();
        let none = TileChanges::default();
        let (mut changes, mut before) = (none.clone(), none.clone());
        for (changed, expected) in &steps {
            for (column, row, tile) in *changed {
                changes.set(("m", &first), (*column, *row), *tile).unwrap();
            }
            // One that never changes, the one that changes, and one that is a step behind.
            let mut frame = frame(0.0, 0.0);
            frame.tick = 10;
            frame.maps = vec![placed(-1.2, &none), placed(0.0, &changes), placed(1.2, &before)];
            let image = renderer.render(&frame, 256, 256).unwrap();
            let alone = |x: f32, map: &TileMap| {
                let mut frame = self::frame(0.0, 0.0);
                frame.tick = 10;
                frame.maps = vec![placed(x, &none)];
                draw(&art(map), &frame, 256, 256)
            };
            for (x, map) in [(-1.2, &first), (0.0, expected)] {
                let alone = alone(x, map);
                let left = ((x + 2.0 - 0.5) * 64.0) as u32;
                for (x, y) in (96..160).flat_map(|y| (left..left + 64).map(move |x| (x, y))) {
                    assert_eq!(pixel(&image, x, y), pixel(&alone, x, y), "{changed:?} {x} {y}");
                }
            }
            before = changes.clone();
        }
        assert_eq!(changes, none);
    }
}

/// A map of so many white tiles of 16 x 16 pixels on each side, called `m`.
fn white(tiles: usize, smooth: bool, rim: Option<Rim>) -> (Art, TileMap) {
    let still = Animation { cells: vec![0], ticks: 10, once: false };
    let sheet = SheetArt {
        sheet: Sheet {
            smooth,
            cell: [16, 16],
            animations: [("still".to_string(), still)].into(),
            ..sheet(None).sheet
        },
        image: Texture { width: 16, height: 16, rgba: vec![255; 1024] },
        relief: None,
    };
    let map = TileMap {
        sheet: "a".to_string(),
        legend: [("#".to_string(), "still".to_string())].into(),
        rows: vec!["#".repeat(tiles); tiles],
        platforms: String::new(),
        rim,
    };
    let art = Art {
        sheets: [("a".to_string(), sheet)].into(),
        maps: [("m".to_string(), map.clone())].into(),
        ..Art::default()
    };
    (art, map)
}

/// A map that fills the picture.
fn filled(changes: &TileChanges) -> Frame {
    let mut frame = frame(0.0, 0.0);
    frame.maps = vec![PlacedMap {
        map: "m".to_string(),
        changes: changes.clone(),
        blocks_light: false,
        item: item([0.0; 3], 4.0),
        paint: Paint::default(),
    }];
    frame
}

#[test]
fn what_was_dug_is_drawn_where_its_edge_is() {
    for smooth in [false, true] {
        let (art, map) = white(4, smooth, None);
        let mut renderer = Renderer::new().unwrap();
        renderer.load(&art).unwrap();
        let mut changes = TileChanges::default();
        let holes = [
            Dig::Ball { middle: [1.9, 2.1], radius: 1.2 },
            Dig::Shape(vec![[2.2, 0.2], [3.8, 0.9], [3.1, 1.7]]),
            Dig::Line { from: [0.0, 3.4], to: [4.0, 3.7], radius: 0.15 },
        ];
        for hole in holes {
            changes.dig(("m", &map), [1.0, 1.0], &hole);
            let image = renderer.render(&filled(&changes), 256, 256).unwrap();
            let mut different = 0;
            for (y, x) in (0..256).flat_map(|y| (0..256).map(move |x| (y, x))) {
                let place = |at: u32| (at as f32 + 0.5) / 64.0;
                let is_solid = changes.is_solid("m", &map, place(x), place(y));
                let color = pixel(&image, x, y);
                assert!(smooth || [WHITE, BLUE].contains(&color), "pixel art has no half colours");
                different += usize::from((color[0] >= 128) != is_solid);
            }
            // The edge goes between the points: up to half of one, which are 4 pixels wide.
            let most = if smooth { 1500 } else { 0 };
            assert!(different <= most, "{hole:?}: {different} pixels with smooth {smooth}");
            let again = draw(&art, &filled(&changes), 256, 256);
            assert!(again.rgba == image.rgba, "a change is as if it had always been so");
        }
    }
}

#[test]
fn the_edge_of_what_was_dug_has_its_own_colour() {
    let rim = Rim { color: [0.0, 1.0, 0.0], width: 0.125 };
    let (art, map) = white(4, false, Some(rim));
    let mut changes = TileChanges::default();
    let hole = Dig::Line { from: [0.0, 2.0], to: [4.0, 2.0], radius: 0.5 };
    changes.dig(("m", &map), [1.0, 1.0], &hole);
    let image = draw(&art, &filled(&changes), 256, 256);
    // The hole starts 96 pixels from the top, and each pixel of the drawing takes 4.
    let column: Vec<_> = (74..102).step_by(4).map(|y| pixel(&image, 30, y)).collect();
    let green = [0, 255, 0];
    assert_eq!(column, [WHITE, WHITE, WHITE, WHITE, green, green, BLUE]);
}

#[test]
fn many_dug_tiles_are_drawn_and_too_many_stay_whole() {
    // The places for 12,769 of them are one square of 113 x 113.
    for (tiles, whole) in [(40, 0), (120, 120 * 120 - 113 * 113)] {
        let (art, map) = white(tiles, true, None);
        let mut changes = TileChanges::default();
        for (row, column) in (0..tiles).flat_map(|row| (0..tiles).map(move |it| (row, it))) {
            let middle = [column as f32 + 0.5, row as f32 + 0.5];
            changes.dig(("m", &map), [1.0, 1.0], &Dig::Ball { middle, radius: 0.35 });
        }
        assert_eq!(changes.dug("m").count(), tiles * tiles);
        let side = tiles as u32 * 8;
        let image = draw(&art, &filled(&changes), side, side);
        let middles =
            (0..side / 8).flat_map(|y| (0..side / 8).map(move |x| (x * 8 + 4, y * 8 + 4)));
        let solid = middles.filter(|(x, y)| pixel(&image, *x, *y) == WHITE).count();
        assert_eq!(solid, whole, "{tiles}");
    }
}

#[test]
fn a_piece_that_was_cut_off_is_drawn_as_when_it_was_in_the_map() {
    let rim = Rim { color: [0.2, 0.4, 0.2], width: 0.1 };
    for smooth in [false, true] {
        let (art, map) = white(4, smooth, Some(rim.clone()));
        let mut changes = TileChanges::default();
        let corners = vec![[1.3, 0.2], [2.8, 0.9], [2.4, 2.9], [0.3, 2.2]];
        let hole = Dig::Shape(corners.clone());
        let around = corners.iter().zip(corners.iter().cycle().skip(1));
        for (from, to) in around {
            changes.dig(("m", &map), [1.0; 2], &Dig::Line { from: *from, to: *to, radius: 0.1 });
        }
        let mut renderer = Renderer::new().unwrap();
        renderer.load(&art).unwrap();
        let before = renderer.render(&filled(&changes), 256, 256).unwrap();
        let pieces = changes.take_loose(("m", &map), [1.0; 2], &hole);
        assert_eq!(pieces.len(), 1);
        let mut frame = filled(&changes);
        for piece in pieces {
            let [left, top, columns, rows] = piece.window().unwrap().map(f32::from);
            assert!(columns < 4.0 && rows < 4.0);
            let mut placed = frame.maps[0].clone();
            placed.changes = piece;
            placed.item.position = [left + columns / 2.0 - 2.0, 2.0 - top - rows / 2.0, 0.0];
            placed.item.size = [columns, rows, 4.0];
            frame.maps.push(placed);
        }
        let alone = renderer.render(&filled(&changes), 256, 256).unwrap();
        assert_eq!(pixel(&alone, 110, 100), BLUE, "it is not there any more");
        let after = renderer.render(&frame, 256, 256).unwrap();
        let bytes = after.rgba.iter().zip(&before.rgba);
        let different = bytes.filter(|(one, two)| one.abs_diff(**two) > 2).count();
        assert!(different < 40, "{different} with smooth {smooth}");
    }
}
