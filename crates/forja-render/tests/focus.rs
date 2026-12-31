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

/// The most that the light of a line differs from the middle between its two neighbours, as a share of `most`.
fn roughest(line: &[f32], most: f32) -> f32 {
    let bends = line.windows(3).map(|it| (it[1] - f32::midpoint(it[0], it[2])).abs() / most);
    bends.fold(0.0, f32::max)
}

#[test]
fn a_soft_edge_has_no_grain_seen_very_near() {
    let renderer = Renderer::new().unwrap();
    let side = SIDE as usize;
    // Each pixel of the map takes several of the picture, and the board is turned so that no row of the map
    // goes along its edge.
    for (sine, cosine) in [(0.0, 1.0), (0.1, 0.995), (0.28, 0.96)] {
        let mut frame = frame(1.0, 0.02);
        // Half the turn of the board, whose edge goes on through the middle of the picture.
        let board = &mut frame.items[1];
        board.rotation = [0.0, sine, 0.0, cosine];
        board.position[0] = sine * sine - cosine * cosine;
        board.position[2] = 2.0 * sine * cosine;
        frame.focused[0].size = [0.4; 3];
        let light = renderer.light(&frame, SIDE, SIDE).unwrap();
        let most = light.iter().map(|it| it[1]).fold(0.0, f32::max);
        let least = light.iter().map(|it| it[1]).fold(most, f32::min);
        assert!(least < most * 0.4, "the edge is in the picture: {least} of {most}");
        for at in (0..side).step_by(7) {
            let row: Vec<f32> = (0..side).map(|x| light[at * side + x][1]).collect();
            let column: Vec<f32> = (0..side).map(|y| light[y * side + at][1]).collect();
            for line in [row, column] {
                let bend = roughest(&line, most);
                assert!(bend < 0.01, "turned {sine}, line {at}: {bend}");
            }
        }
    }
}

#[test]
fn what_leans_away_from_the_sun_does_not_shade_itself() {
    let renderer = Renderer::new().unwrap();
    let mut focused = frame(1.0, 0.2);
    // The edge of the board falls in the middle of the picture.
    focused.sun.direction = [0.9, 0.44, 0.0];
    focused.items[1].position[0] = 0.9 / 0.44 - 1.0;
    focused.focused[0].size = [0.4; 3];
    let plain = Frame { focused: Vec::new(), ..focused.clone() };
    // The light of a row or a column as if all of it were in one place, which does not depend on how soft it is.
    let [soft, usual] = [&focused, &plain].map(|it| {
        let light = renderer.light(it, SIDE, SIDE).unwrap();
        let most = light.iter().map(|it| it[1]).fold(0.0, f32::max);
        light.iter().map(|it| it[1] / most).sum::<f32>() / light.len() as f32
    });
    assert!((0.3..0.7).contains(&usual) && (soft - usual).abs() < 0.012, "{soft} {usual}");
}
