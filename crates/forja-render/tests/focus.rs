//! Needs a graphics driver; on a computer without a graphics card, Mesa's software one.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_render::{Art, Frame, Item, PlacedLamp, Renderer};
use forja_schema::{Camera, Lamp, Pixels, Projection, Shape, Sun};

const SIDE: u32 = 240;
/// How wide the real sun is seen: the metres of the edge of a shadow for each metre that it falls.
const SUN: f32 = 0.0093;

fn item(position: [f32; 3], size: [f32; 3]) -> Item {
    let rotation = [0.0, 0.0, 0.0, 1.0];
    Item { id: 1, shape: Shape::Box, position, rotation, size, color: [0.8; 3] }
}

/// A floor seen from above, `metres` wide, and a board over it that covers its left half.
fn frame(height: f32, metres: f32) -> Frame {
    let projection = Projection::Orthographic { height: metres };
    // It looks from under the board.
    let camera =
        Camera { position: [0.0, height / 2.0, 0.0], target: [0.001, 0.0, 0.0], projection };
    let floor = item([0.0, -0.05, 0.0], [4.0, 0.1, 4.0]);
    let board = item([-1.0, height + 0.005, 0.0], [2.0, 0.01, 4.0]);
    let sun =
        Sun { direction: [0.0, 1.0, 0.0], color: [1.0; 3], ambient: [0.0; 3], ..Sun::default() };
    let sun = Sun { shadows: true, ..sun };
    let focused = vec![item([0.0; 3], [metres; 3])];
    Frame { items: vec![floor, board], sun, focused, ..Frame::new(camera, [0.0; 3]) }
}

/// Metres in which the light goes from a tenth to nine tenths, along the middle row or column.
fn edge(renderer: &Renderer, frame: &Frame, metres: f32) -> f32 {
    let light = renderer.light(frame, SIDE, SIDE).unwrap();
    let side = SIDE as usize;
    let row: Vec<f32> = (0..side).map(|at| light[side / 2 * side + at][1]).collect();
    let column: Vec<f32> = (0..side).map(|at| light[at * side + side / 2][1]).collect();
    let spread = |line: &[f32]| {
        let most = line.iter().copied().fold(0.0, f32::max);
        let between = line.iter().filter(|it| (0.1..0.9).contains(&(**it / most))).count();
        (between, most - line.iter().copied().fold(most, f32::min))
    };
    let (row, column) = (spread(&row), spread(&column));
    let (between, change) = if row.1 > column.1 { row } else { column };
    assert!(change > 0.1, "there is a shadow");
    between as f32 * metres / SIDE as f32
}

#[test]
fn the_shadow_of_what_matters_is_as_soft_as_the_real_sun_leaves_it() {
    let renderer = Renderer::new().unwrap();
    let soft = |height: f32| edge(&renderer, &frame(height, 0.1), 0.1);
    for height in [0.5, 1.0] {
        let share = soft(height) / (height * SUN);
        assert!((0.4..0.9).contains(&share), "{height} metres: {share}");
    }
    assert!(soft(0.25) < soft(1.0) / 2.5, "the nearer the finer");
}

#[test]
fn a_lamp_leaves_a_shadow_as_soft_as_it_is_large() {
    let renderer = Renderer::new().unwrap();
    let soft = |size: f32| {
        let dark = Sun { color: [0.0; 3], ambient: [0.0; 3], ..Sun::default() };
        let lamp = Lamp { shadows: true, ..Lamp::default() };
        let lamps = vec![PlacedLamp { lamp, item: item([0.0, 2.0, 0.0], [size; 3]) }];
        edge(&renderer, &Frame { sun: dark, lamps, ..frame(1.0, 0.5) }, 0.5)
    };
    // The board is halfway, so the edge is as wide as the lamp.
    for size in [0.05, 0.1] {
        let share = soft(size) / size;
        assert!((0.4..0.9).contains(&share), "{size} metres: {share}");
    }
}

#[test]
fn nothing_changes_without_what_matters_nor_in_pixel_art() {
    let mut renderer = Renderer::new().unwrap();
    let focused = frame(1.0, 0.1);
    let plain = Frame { focused: Vec::new(), ..focused.clone() };
    let [with, without] = [&focused, &plain].map(|it| renderer.render(it, SIDE, SIDE).unwrap());
    assert!(with != without);
    let pixels = Some(Pixels { width: 64, height: 64, palette: Vec::new() });
    renderer.load(&Art { pixels, ..Art::default() }).unwrap();
    let [with, without] = [&focused, &plain].map(|it| renderer.render(it, SIDE, SIDE).unwrap());
    assert!(with == without);
}
