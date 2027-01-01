#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use forja_schema::Animation;

use super::*;

const SIDE: u32 = 24;
const GREY: [u8; 4] = [128, 128, 128, 255];
const CLEAR: [u8; 4] = [0; 4];

fn sheet(cells: &[u32], smooth: bool, volume: f32) -> Sheet {
    let still = Animation { cells: cells.to_vec(), ticks: 1, once: false };
    Sheet {
        image: "a.png".to_string(),
        relief: None,
        volume,
        lit: false,
        smooth,
        thick: false,
        cell: [SIDE, SIDE],
        animations: [("still".to_string(), still)].into(),
    }
}

/// `cells` drawings of `SIDE` pixels in a row.
fn image(cells: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Texture {
    let width = SIDE * cells;
    let rgba = (0..SIDE).flat_map(|y| (0..width).map(move |x| (x, y)));
    Texture { width, height: SIDE, rgba: rgba.flat_map(|(x, y)| color(x, y)).collect() }
}

/// How much a pixel looks to the right and up, and how much it swells.
fn at(relief: &Texture, x: u32, y: u32) -> [i32; 3] {
    let start = ((y * relief.width + x) * 4) as usize;
    let part = |it: usize| i32::from(relief.rgba[start + it]);
    [part(0) - 128, part(1) - 128, part(3)]
}

fn disc(x: u32, y: u32) -> [u8; 4] {
    let away = |it: u32| it as f32 + 0.5 - SIDE as f32 / 2.0;
    if away(x) * away(x) + away(y) * away(y) < 100.0 { GREY } else { CLEAR }
}

#[test]
fn a_disc_of_one_colour_becomes_a_round_cushion() {
    for smooth in [false, true] {
        let relief = volume_of(&image(1, disc), &sheet(&[0], smooth, 1.0));
        let [left, middle, right] = [3, 12, 20].map(|x| at(&relief, x, 12));
        assert!(left[0] < -40 && right[0] > 40, "{left:?} {right:?}");
        assert!(at(&relief, 12, 3)[1] > 40 && at(&relief, 12, 20)[1] < -40);
        assert!(middle[0].abs() < 12 && middle[1].abs() < 12, "{middle:?}");
        assert!(middle[2] > 240 && left[2] < 160, "{middle:?} {left:?}");
        assert_eq!(at(&relief, 0, 0), [0; 3], "what is clear");
    }
}

#[test]
fn more_volume_is_steeper_and_none_is_flat() {
    let tilt = |volume| -at(&volume_of(&image(1, disc), &sheet(&[0], true, volume)), 6, 12)[0];
    let [none, half, one, two] = [0.0, 0.5, 1.0, 2.0].map(tilt);
    assert!(none == 0 && half > 0 && one > half && two > one, "{none} {half} {one} {two}");
}

#[test]
fn a_dark_line_is_a_groove_and_a_full_tile_has_no_outline() {
    let tile = |x: u32, _| if x == 12 { [20, 20, 20, 255] } else { GREY };
    let relief = volume_of(&image(1, tile), &sheet(&[0], false, 1.0));
    assert!(at(&relief, 11, 9)[0] > 30 && at(&relief, 13, 9)[0] < -30, "both sides look into it");
    let plain = volume_of(&image(1, |_, _| GREY), &sheet(&[0], false, 1.0));
    let is_flat = |(x, y)| at(&plain, x, y)[..2].iter().all(|it| it.abs() <= 1);
    assert!((0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))).all(is_flat));
}

#[test]
fn each_cell_is_worked_out_alone_and_only_those_that_are_shown() {
    // The second one is full, and the third is not shown.
    let color = |x: u32, y| if x / SIDE == 1 { GREY } else { disc(x % SIDE, y) };
    let relief = volume_of(&image(3, color), &sheet(&[0, 1], false, 1.0));
    let alone = volume_of(&image(1, disc), &sheet(&[0], false, 1.0));
    for y in 0..SIDE {
        for x in 0..SIDE {
            assert_eq!(at(&relief, x, y), at(&alone, x, y));
            assert_eq!(at(&relief, x + 2 * SIDE, y), [0; 3]);
        }
    }
}

#[test]
fn a_large_drawing_swells_as_a_small_one() {
    let large = |x: u32, y: u32| disc(x / 20, y / 20);
    let side = SIDE * 20;
    let rgba = (0..side).flat_map(|y| (0..side).flat_map(move |x| large(x, y)));
    let image = Texture { width: side, height: side, rgba: rgba.collect() };
    let relief = volume_of(&image, &Sheet { cell: [side; 2], ..sheet(&[0], true, 1.0) });
    let small = volume_of(&self::image(1, disc), &sheet(&[0], true, 1.0));
    for x in [6, 9, 12, 15, 17] {
        let (large, small) = (at(&relief, x * 20 + 10, 250), at(&small, x, 12));
        assert!((0..3).all(|it| large[it].abs_diff(small[it]) < 30), "{x}: {large:?} {small:?}");
    }
}

#[test]
fn a_drawing_with_nothing_or_of_one_pixel_is_no_problem() {
    let nothing = volume_of(&image(1, |_, _| CLEAR), &sheet(&[0], true, 1.0));
    assert!(nothing.rgba.as_chunks().0.iter().all(|it| *it == FLAT));
    let one = Texture { width: 1, height: 1, rgba: GREY.to_vec() };
    let relief = volume_of(&one, &Sheet { cell: [1, 1], ..sheet(&[0], false, 4.0) });
    assert_eq!(at(&relief, 0, 0)[..2], [0, 0]);
}
