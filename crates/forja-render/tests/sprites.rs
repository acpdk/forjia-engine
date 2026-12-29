//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use forja_render::{Art, Frame, Image, Item, PlacedMap, PlacedSprite, Renderer, SheetArt};
use forja_schema::{
    Animation, Borders, Camera, Paint, Pixels, Projection, Shape, Sheet, Sprite, TileChanges,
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
    let animation =
        |cells: &[u32]| Animation { cells: cells.to_vec(), ticks: 10, once: false, borders: None };
    let animations = [("blink", animation(&[0, 1])), ("still", animation(&[0]))];
    SheetArt {
        sheet: Sheet {
            image: "a.png".to_string(),
            relief: None,
            smooth: false,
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
    PlacedSprite { sprite, item: item(position, 0.25), paint: Default::default() }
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

/// The numbers from 0 to 23 as colours that no other one looks like.
fn color_of(cell: usize) -> [u8; 3] {
    let cell = u8::try_from(cell).unwrap();
    [55 + cell % 4 * 60, 55 + cell / 4 % 4 * 60, 55 + cell / 16 * 60]
}

/// 6 x 4 cells, each of one colour. `ground` is a block at cell 1, with its inner corners in 4, and
/// after 10 ticks at cell 7. `ore` is cell 23.
fn ground(smooth: bool, borders: Borders) -> SheetArt {
    let (columns, rows, side) = (6, 4, 8);
    let pixels = (0..rows * side).flat_map(|y| (0..columns * side).map(move |x| (x, y)));
    let rgba = pixels.flat_map(|(x, y)| {
        let [red, green, blue] = color_of(y / side * columns + x / side);
        [red, green, blue, 255]
    });
    let rgba = rgba.collect();
    let animation = |cells: &[u32], borders| Animation {
        cells: cells.to_vec(),
        ticks: 10,
        once: false,
        borders,
    };
    let animations = [
        ("ground".to_string(), animation(&[1, 7], Some(borders))),
        ("ore".to_string(), animation(&[23], None)),
    ];
    SheetArt {
        sheet: Sheet {
            image: "a.png".to_string(),
            relief: None,
            smooth,
            cell: [side as u32; 2],
            animations: animations.into(),
        },
        image: Texture { width: (columns * side) as u32, height: (rows * side) as u32, rgba },
        relief: None,
    }
}

/// The cell that a quarter of a tile of ground shows, from what a person would say of its corner.
fn cell_of_quarter(is_ground: impl Fn(i32, i32) -> bool, right: bool, low: bool) -> usize {
    let (x, y) = (if right { 1 } else { -1 }, if low { 1 } else { -1 });
    let (beside, over) = (is_ground(x, 0), is_ground(0, y));
    if beside && over && !is_ground(x, y) {
        return 3;
    }
    let part = |is_free: bool, is_end: bool| if !is_free { 1 } else { usize::from(is_end) * 2 };
    part(!beside, right) + part(!over, low) * 6
}

#[test]
fn ground_gets_its_borders_from_its_neighbours() {
    // Every group of neighbours that a tile may have is somewhere, also at the edges of the map.
    let is_ground = |column: i32, row: i32| (column * 7 + row * row * 5 + column * row) % 11 < 7;
    let is_ore = |column: i32, row: i32| (column + row * 3) % 7 == 0;
    let text = |row: i32| -> String {
        let tile = |column| match (is_ground(column, row), is_ore(column, row)) {
            (true, true) => 'o',
            (true, false) => '#',
            _ => '.',
        };
        (0..16).map(tile).collect()
    };
    let map = TileMap {
        sheet: "a".to_string(),
        legend: [("#", "ground"), ("o", "ore")]
            .map(|(tile, name)| (tile.to_string(), name.to_string()))
            .into(),
        rows: (0..16).map(text).collect(),
        platforms: String::new(),
    };
    for smooth in [false, true] {
        let sheet =
            ground(smooth, Borders { joins: ["ore".to_string()].into(), inner_corners: true });
        let mut seen = std::collections::BTreeSet::new();
        let art = Art {
            sheets: [("a".to_string(), sheet)].into(),
            maps: [("m".to_string(), map.clone())].into(),
            ..Art::default()
        };
        let mut frame = frame(0.0, 0.0);
        frame.maps = vec![PlacedMap {
            map: "m".to_string(),
            changes: TileChanges::default(),
            item: item([0.0; 3], 4.0),
            paint: Paint::default(),
        }];
        for (tick, first) in [(0, 1), (10, 7)] {
            frame.tick = tick;
            // Each tile is 16 pixels wide.
            let image = draw(&art, &frame, 256, 256);
            for (x, y) in (0..32).flat_map(|y| (0..32).map(move |x| (x, y))) {
                let (column, row) = (x / 2, y / 2);
                let found = pixel(&image, x as u32 * 8 + 4, y as u32 * 8 + 4);
                let near = |right, down| {
                    let (column, row) = (column + right, row + down);
                    let is_outside = [column, row].iter().any(|it| !(0..16).contains(it));
                    is_outside || is_ground(column, row)
                };
                let expected = match (is_ground(column, row), is_ore(column, row)) {
                    (false, _) => BLUE,
                    (true, true) => color_of(23),
                    (true, false) => {
                        let part = cell_of_quarter(near, x % 2 == 1, y % 2 == 1);
                        seen.insert(part);
                        color_of(first + part)
                    }
                };
                assert_eq!(found, expected, "{smooth} {tick}: tile {column} {row}, {x} {y}");
            }
        }
        assert_eq!(seen.len(), 10, "{seen:?}");
    }
}

type Changed<'a> = &'a [(usize, usize, char)];

#[test]
fn a_changed_tile_is_drawn_as_if_the_map_had_always_been_so() {
    let map = |rows: &[&str]| TileMap {
        sheet: "a".to_string(),
        legend: [("#".to_string(), "ground".to_string()), ("o".to_string(), "ore".to_string())]
            .into(),
        rows: rows.iter().map(|it| it.to_string()).collect(),
        platforms: String::new(),
    };
    let first = map(&["####", "####", "..#.", "####"]);
    let steps: [(Changed, TileMap); 4] = [
        (&[(1, 1, '.')], map(&["####", "#.##", "..#.", "####"])),
        (&[(3, 2, 'o'), (0, 0, '.')], map(&[".###", "#.##", "..#o", "####"])),
        (&[], map(&[".###", "#.##", "..#o", "####"])),
        (&[(1, 1, '#'), (3, 2, '.'), (0, 0, '#')], first.clone()),
    ];
    for has_borders in [true, false] {
        let mut sheet = ground(false, Borders::default());
        if !has_borders {
            sheet.sheet.animations.get_mut("ground").unwrap().borders = None;
        }
        let art = |map: &TileMap| Art {
            sheets: [("a".to_string(), sheet.clone())].into(),
            maps: [("m".to_string(), map.clone())].into(),
            ..Art::default()
        };
        let placed = |x: f32, changes: &TileChanges| PlacedMap {
            map: "m".to_string(),
            changes: changes.clone(),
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
            frame.maps = vec![placed(-1.2, &none), placed(0.0, &changes), placed(1.2, &before)];
            let image = renderer.render(&frame, 256, 256).unwrap();
            let alone = |x: f32, map: &TileMap| {
                let mut frame = self::frame(0.0, 0.0);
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
