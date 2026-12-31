//! The light that bounces across x and y in a flat level. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_assets::Texture;
use forja_render::{
    Art, Frame, Image, Item, MOST_SPREAD, PlacedLamp, PlacedMap, PlacedSprite, Quality, Renderer,
    SheetArt,
};
use forja_schema::{
    Animation, Camera, Dig, Lamp, Look, Paint, Projection, Shape, Sheet, Sprite, Sun, TileChanges,
    TileMap,
};

/// Pixels of a side of the picture, which shows 8 metres.
const SIDE: u32 = 128;

fn sheet(lit: bool, [red, green, blue]: [u8; 3]) -> SheetArt {
    let still = Animation { cells: vec![0], ticks: 10, once: false };
    SheetArt {
        sheet: Sheet {
            image: "a.png".to_string(),
            relief: None,
            volume: 0.0,
            thick: false,
            smooth: false,
            lit,
            cell: [8, 8],
            animations: [("still".to_string(), still)].into(),
        },
        image: Texture { width: 8, height: 8, rgba: [red, green, blue, 255].repeat(64) },
        relief: None,
    }
}

/// A wall of tiles from top to bottom.
fn ground() -> TileMap {
    TileMap {
        platforms: String::new(),
        rim: None,
        sheet: "white".to_string(),
        legend: [("#".to_string(), "still".to_string())].into(),
        rows: vec!["#".to_string(); 8],
    }
}

fn renderer() -> Renderer {
    let sheets = [
        ("white", sheet(true, [255; 3])),
        ("red", sheet(true, [255, 20, 20])),
        ("lava", sheet(false, [255, 80, 0])),
    ];
    let mut thick = sheet(false, [255, 80, 0]);
    thick.sheet.thick = true;
    let sheets = sheets.into_iter().chain([("thick lava", thick)]);
    let art = Art {
        sheets: sheets.map(|(name, it)| (name.to_string(), it)).collect(),
        maps: [("ground".to_string(), ground())].into(),
        looks: vec![Look { bounced_light: true, ..Look::default() }],
        ..Art::default()
    };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer
}

fn item(position: [f32; 3], [width, height]: [f32; 2]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item {
        id: 0,
        shape: Shape::Box,
        position,
        rotation,
        size: [width, height, 0.1],
        color: [1.0; 3],
    }
}

/// What stops the light.
fn wall(sheet: &str, [x, y]: [f32; 2], size: [f32; 2]) -> PlacedSprite {
    let (sheet, animation) = (sheet.to_string(), "still".to_string());
    let sprite = Sprite { sheet, animation, start: 0, flipped: false };
    let item = item([x, y, 0.0], size);
    PlacedSprite { sprite, item, paint: Paint::default(), blocks_light: true }
}

/// A white background with walls before it, and light from all sides of so much.
fn frame(walls: Vec<PlacedSprite>, ambient: f32) -> Frame {
    let projection = Projection::Orthographic { height: 8.0 };
    let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
    let mut back = wall("white", [0.0; 2], [30.0; 2]);
    back.item.position[2] = -1.0;
    back.blocks_light = false;
    Frame {
        sprites: [vec![back], walls].concat(),
        sun: Sun { color: [0.0; 3], ambient: [ambient; 3], ..Sun::default() },
        look: Some(Look { bounced_light: true, smooth_edges: false, ..Look::default() }),
        tick_seconds: 1.0 / 60.0,
        ..Frame::new(camera, [0.0; 3])
    }
}

fn with_lamp(frame: Frame, [x, y]: [f32; 2]) -> Frame {
    let lamp = Lamp { color: [4.0; 3], reach: 20.0, flat_shadows: true, ..Lamp::default() };
    Frame { lamps: vec![PlacedLamp { lamp, item: item([x, y, 0.0], [0.1; 2]) }], ..frame }
}

fn draw(frame: &Frame) -> Image {
    renderer().render(frame, SIDE, SIDE).unwrap()
}

fn pixel(image: &Image, [x, y]: [f32; 2]) -> [u8; 3] {
    let place = |metres: f32| ((metres + 4.0) * SIDE as f32 / 8.0) as u32;
    let at = ((place(-y) * SIDE + place(x)) * 4) as usize;
    [image.rgba[at], image.rgba[at + 1], image.rgba[at + 2]]
}

#[test]
fn the_light_of_a_lamp_goes_around_a_wall_with_the_colour_of_what_it_hits() {
    // The place is behind the wall, and only the thing at the top sees both it and the lamp.
    let scene = |top: &str| {
        let walls = vec![wall("white", [0.0, -2.0], [1.0, 5.0]), wall(top, [0.0, 3.5], [8.0, 1.0])];
        with_lamp(frame(walls, 0.0), [-2.0, 0.0])
    };
    let place = [1.0, -1.0];
    let mut without = scene("white");
    without.look.as_mut().unwrap().bounced_light = false;
    assert_eq!(pixel(&draw(&without), place), [0; 3]);
    let [red, green, _] = pixel(&draw(&scene("white")), place);
    assert!(red > 10 && red.abs_diff(green) <= 2, "{red} {green}");
    let [red, green, _] = pixel(&draw(&scene("red")), place);
    assert!(red > green + 8, "{red} {green}");
}

#[test]
fn the_light_from_all_sides_only_enters_through_openings() {
    let room = |roof: f32| {
        let side = |x| wall("white", [x, 0.0], [1.0, 5.0]);
        let level = |y, width| wall("white", [0.0, y], [width, 1.0]);
        frame(vec![side(-2.5), side(2.5), level(-2.5, 6.0), level(2.5, roof)], 0.8)
    };
    let [closed, open] = [6.0, 1.0].map(|roof| draw(&room(roof)));
    assert_eq!(pixel(&closed, [0.0; 2]), [0; 3]);
    assert!(pixel(&closed, [3.7, 0.0])[0] > 100, "outside");
    let [near, far] = [1.5, -1.5].map(|y| pixel(&open, [1.0, y])[0]);
    assert!(near > far + 10 && far > 10, "{near} {far}");
}

#[test]
fn what_is_not_lit_and_stops_the_light_gives_its_own() {
    for sheet in ["lava", "thick lava"] {
        let image = draw(&frame(vec![wall(sheet, [0.0, -3.0], [4.0, 1.0])], 0.0));
        let [near, far] = [-1.5, 3.0].map(|y| pixel(&image, [0.0, y]));
        assert!(near[0] > near[1] + 20 && near[0] > far[0] + 20, "{sheet} {near:?} {far:?}");
    }
    let mut behind = frame(vec![wall("lava", [0.0, -3.0], [4.0, 1.0])], 0.0);
    behind.sprites.push(wall("white", [0.0, -1.0], [30.0, 1.0]));
    assert_eq!(pixel(&draw(&behind), [0.0, 2.0]), [0; 3], "behind a wall");
}

#[test]
fn it_is_shared_out_between_pictures_only_while_something_changes_and_ends_the_same() {
    let renderer = renderer();
    let picture = |tick: u16, spread| {
        // The lamp moves in the first pictures, and then the camera does.
        let x = f32::from(tick.min(20)) * 0.05 - 2.5;
        let walls =
            vec![wall("red", [0.0, -2.0], [1.0, 5.0]), wall("white", [0.0, 3.5], [8.0, 1.0])];
        let mut frame = with_lamp(frame(walls, 0.1), [x, 0.0]);
        let along = f32::from(tick.saturating_sub(50)) * 0.01;
        frame.camera.position[0] = along;
        frame.camera.target[0] = along;
        frame.quality = Quality { spread, ..Quality::default() };
        frame.tick = tick.into();
        frame
    };
    let next = |tick, spread| {
        let image = renderer.render_next(&picture(tick, spread), SIDE, SIDE).unwrap();
        (image, renderer.had_shared_work())
    };
    for tick in 0..20 {
        assert!(next(tick, MOST_SPREAD).1, "{tick}");
    }
    for tick in 20..49 {
        next(tick, MOST_SPREAD);
    }
    let still = next(49, MOST_SPREAD);
    assert!(!still.1, "nothing changes");
    let alone = draw(&picture(49, 1));
    assert!(still.0.rgba == alone.rgba, "the same as a picture alone");
    for tick in 50..55 {
        let (image, had_work) = next(tick, MOST_SPREAD);
        assert!(!had_work, "a camera that moves a little sees the same light");
        assert!(image.rgba == draw(&picture(tick, 1)).rgba, "{tick}");
    }
}

#[test]
fn it_enters_through_a_hole_as_soon_as_it_is_dug() {
    let mut frame = with_lamp(frame(Vec::new(), 0.0), [-2.5, 0.0]);
    frame.maps = vec![PlacedMap {
        changes: TileChanges::default(),
        map: "ground".to_string(),
        item: item([0.0; 3], [1.0, 8.0]),
        paint: Paint::default(),
        blocks_light: true,
    }];
    let renderer = renderer();
    // The last hole is inside tiles that were already dug.
    let [closed, one, two] = [None, Some(4.1), Some(3.7)].map(|hole| {
        if let Some(height) = hole {
            let hole = Dig::Line { from: [-1.0, height], to: [2.0, height], radius: 0.4 };
            frame.maps[0].changes.dig(("ground", &ground()), [1.0, 1.0], &hole);
        }
        for tick in 0..30 {
            frame.tick = tick;
            renderer.render_next(&frame, SIDE, SIDE).unwrap();
        }
        let image = renderer.render_next(&frame, SIDE, SIDE).unwrap();
        assert!(image.rgba == draw(&frame).rgba, "the same as a picture alone, {hole:?}");
        image
    });
    let [before, after] = [&closed, &one].map(|it| pixel(it, [1.5, -2.0])[0]);
    assert!(after > before + 20, "{before} {after}");
    assert!(one.rgba != two.rgba);
}
