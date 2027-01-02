//! Models that are in many places. Needs a graphics driver, such as Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod ball;

use std::collections::BTreeMap;
use std::sync::Arc;

use ball::ball;
use forja_render::{
    Art, Frame, Item, MaterialArt, PlacedGroup, PlacedModel, Renderer, SeenDistances,
};
use forja_schema::{Camera, Coat, MaterialCorners, Projection, Shape, Sun, Wind};
use glam::Quat;

const SIDE: u32 = 160;

fn item(shape: Shape, position: [f32; 3], size: [f32; 3]) -> Item {
    Item { id: 1, shape, position, rotation: [0.0, 0.0, 0.0, 1.0], size, color: [1.0; 3] }
}

fn model(item: Item) -> PlacedModel {
    let expression = BTreeMap::new();
    PlacedModel { model: "ball".to_string(), animation: None, expression, coat: None, item }
}

/// A floor, the same with many balls that are models of their own, and with a group of them.
fn frames() -> [Frame; 3] {
    let copies: Vec<[f32; 5]> = (0..60_u8)
        .map(|it| {
            let (column, row) = (f32::from(it % 6), f32::from(it / 6));
            [column * 3.0 - 7.5, 0.0, 4.0 - row * 9.0, column * 40.0, 0.6 + row * 0.1]
        })
        .collect();
    let one_by_one = copies.iter().zip(1..).map(|([x, y, z, turn, size], id)| {
        let turn = Quat::from_rotation_y(turn.to_radians()).to_array();
        let place = [*x, *y + *size, *z];
        let item = item(Shape::Box, place, [2.0 * size; 3]);
        model(Item { id, rotation: turn, ..item })
    });
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let camera = Camera { position: [0.0, 6.0, 14.0], target: [0.0, 0.0, 0.0], projection };
    let floor = Item { id: 100, ..item(Shape::Box, [0.0, -0.5, -40.0], [120.0, 1.0, 120.0]) };
    let direction = [1.0, 1.0, 0.5];
    let sun =
        Sun { direction, color: [0.6; 3], ambient: [0.1; 3], shadows: true, ..Sun::default() };
    let empty = Frame { sun, items: vec![floor], ..Frame::new(camera, [0.0; 3]) };
    let apart = Frame { models: one_by_one.collect(), ..empty.clone() };
    let whole = model(item(Shape::Box, [0.0; 3], [2.0; 3]));
    let group = PlacedGroup { model: whole, copies: Arc::new(copies) };
    let together = Frame { groups: vec![group], ..empty.clone() };
    [empty, apart, together]
}

fn renderer() -> Renderer {
    let art = Art { models: [("ball".to_string(), ball(64))].into(), ..Art::default() };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer
}

/// How many pixels change from the first frame to the second, and from the second to the third.
fn changes(frames: &[Frame; 3]) -> [usize; 2] {
    let draw = |frame| renderer().render(frame, SIDE, SIDE).unwrap().rgba;
    let pictures = frames.each_ref().map(draw);
    [different(&pictures[0], &pictures[1]), different(&pictures[1], &pictures[2])]
}

#[test]
fn a_group_looks_as_its_copies_one_by_one() {
    let [shown, wrong] = changes(&frames());
    assert!(shown > 2_000, "{shown}");
    // Copies that need about the same detail are drawn with the same one, so some edges change.
    assert!(wrong * 25 < shown, "{wrong} of {shown}");
}

#[test]
fn the_sun_and_a_rehearsal_see_a_group_with_nothing_around() {
    let frames = frames().map(|frame| Frame { items: Vec::new(), ..frame });
    let [shown, wrong] = changes(&frames);
    assert!(shown > 2_000, "{shown}");
    assert!(wrong * 25 < shown, "{wrong} of {shown}");
    let ends = frames.each_ref().map(|frame| {
        let mut seen = SeenDistances::default();
        seen.look(&renderer(), frame).unwrap();
        seen.shadow_ends()
    });
    assert_eq!(ends[0], None);
    assert!(ends[1].is_some() && ends[2].is_some(), "{ends:?}");
}

#[test]
fn small_copies_around_the_camera_leave_a_large_one_its_detail() {
    // With all the detail they have 1,000 million triangles, more than a picture may have.
    let near = [0.0, 0.0, -3.0, 0.0, 1.0];
    let small = (0..19_600_u16).map(|it| {
        let (column, row) = (f32::from(it % 140), f32::from(it / 140));
        [column * 0.2 - 14.0, -2.0, 14.0 - row * 0.2, 0.0, 0.01]
    });
    let projection = Projection::Perspective { fov_degrees: 60.0 };
    let camera = Camera { position: [0.0, 1.0, 0.0], target: [0.0, 1.0, -3.0], projection };
    let sun = Sun { direction: [1.0, 1.0, 0.5], color: [0.6; 3], ..Sun::default() };
    let empty = Frame { sun, ..Frame::new(camera, [0.0; 3]) };
    let with = |copies: Vec<[f32; 5]>| {
        let whole = model(item(Shape::Box, [0.0; 3], [2.0; 3]));
        let group = PlacedGroup { model: whole, copies: Arc::new(copies) };
        Frame { groups: vec![group], ..empty.clone() }
    };
    let frames =
        [empty.clone(), with(vec![near]), with(std::iter::once(near).chain(small).collect())];
    let art = Art { models: [("ball".to_string(), ball(160))].into(), ..Art::default() };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    let pictures = frames.each_ref().map(|frame| renderer.render(frame, SIDE, SIDE).unwrap().rgba);
    // The upper half, where no small copy is seen.
    let half = pictures.each_ref().map(|it| &it[..it.len() / 2]);
    assert_ne!(half[0], half[1]);
    assert!(half[1] == half[2], "the large one changes");
}

/// The same with a material that leans with the wind, and more as time goes by.
fn windy(frames: [Frame; 3], speed: f32, tick: u64) -> [Frame; 3] {
    let coat = Coat { name: "leaning".to_string(), numbers: BTreeMap::new() };
    frames.map(|mut frame| {
        let models = frame.models.iter_mut().chain(frame.groups.iter_mut().map(|it| &mut it.model));
        models.for_each(|it| it.coat = Some(coat.clone()));
        let wind = Wind { direction: [2.0, 0.0, 0.0], speed, gusts: 0.0 };
        Frame { wind: Some(wind), tick, tick_seconds: 1.0 / 120.0, ..frame }
    })
}

fn windy_renderer() -> Renderer {
    let source = "fn surface(at: At, plain: Surface) -> Surface { return plain; }
        fn corner(at: At) -> vec3f {
            let tall = at.own.y / at.size.y + 0.5;
            return at.own + at.wind * tall * 0.1 * at.seconds;
        }";
    let material = MaterialArt {
        source: source.to_string(),
        numbers: BTreeMap::new(),
        images: BTreeMap::new(),
        corners: Some(MaterialCorners { cells: 1, reach: 1.5, near_camera: false }),
        sees_behind: false,
        reads_grid: false,
        fills: false,
    };
    let art = Art {
        models: [("ball".to_string(), ball(64))].into(),
        materials: [("leaning".to_string(), material)].into(),
        ..Art::default()
    };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&art).unwrap();
    renderer
}

/// How many pixels of two pictures are clearly different.
fn different(a: &[u8], b: &[u8]) -> usize {
    let pixels = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    pixels.filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 12)).count()
}

#[test]
fn a_group_goes_with_the_wind_of_the_scene_as_its_copies_one_by_one() {
    let draw = |frame: &Frame| windy_renderer().render(frame, SIDE, SIDE).unwrap().rgba;
    let [_, _, still] = windy(frames(), 0.0, 120);
    let [_, apart, together] = windy(frames(), 10.0, 120).map(|it| draw(&it));
    let moved = different(&draw(&still), &together);
    let wrong = different(&apart, &together);
    assert!(moved > 1_000, "{moved}");
    assert!(wrong * 20 < moved, "{wrong} of {moved}");
}

#[test]
fn the_shadows_of_a_group_go_with_the_wind_too() {
    let renderer = windy_renderer();
    let draw = |renderer: &Renderer, tick| {
        let [_, _, group] = windy(frames(), 10.0, tick);
        renderer.render(&group, SIDE, SIDE).unwrap().rgba
    };
    let first = draw(&renderer, 0);
    for tick in [2, 30, 60, 120] {
        // What the renderer keeps of the pictures before is not seen.
        let wrong = different(&draw(&renderer, tick), &draw(&windy_renderer(), tick));
        assert_eq!(wrong, 0, "{tick}");
    }
    assert!(different(&first, &draw(&renderer, 120)) > 1_000);
}
