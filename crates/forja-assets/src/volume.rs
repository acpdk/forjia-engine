//! The relief of a flat drawing, worked out from the drawing alone.
//!
//! It adds two things. The *body*: the drawing swells like a cushion, down to nothing at its outline
//! and lower where its colour changes at once or a dark line crosses it. The *grain*: what is lighter
//! than its surroundings stands out a little.
//!
//! Only sums, products and square roots, so that it is the same on every system.

// Every place is read within the grid that was made with its size.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use forja_schema::Sheet;

use crate::{Texture, in_parallel};

/// Longest side of the grid on which the body is worked out. Its slopes are gentle, so a large
/// drawing needs no more.
const BODY_SIDE: usize = 160;
/// Rounds that work out the body.
const ROUNDS: usize = 180;
/// How far each round goes past the average of the neighbours, which needs fewer rounds.
const PUSH: f32 = 1.85;
/// Thickest a body is, as a part of the shortest side of what is drawn.
const THICKNESS: f32 = 0.45;
/// Difference of colour, from 0 to 1, that counts half as an edge.
const EDGE: f32 = 0.16;
/// How much an edge within the drawing holds the body down.
const EDGE_HOLD: f32 = 0.35;
/// How much a dark line holds it down.
const LINE_HOLD: f32 = 1.0;
/// How much the clear part of a place at the outline holds it down.
const CLEAR_HOLD: f32 = 4.0;
/// Least part of a place that is drawn for it to have a body.
const LEAST_COVER: f32 = 0.05;
/// Darkest surroundings, so that small differences in the dark are no great relief.
const LEAST_LIGHT: f32 = 0.12;
/// Steepest slope, so that the outline still looks a little to the front.
const STEEPEST: f32 = 1.6;
/// How much stronger the relief of pixel art is: with so few pixels a gentle one is not seen.
const PIXELS_STRONGER: f32 = 1.7;
/// A clear place that looks to the front.
const FLAT: [u8; 4] = [128, 128, 255, 0];

/// The relief that `sheet.volume` asks for the cells of `image` that its animations show: a normal
/// map, with red to the right, green up and blue to the front. Its opacity is how much each pixel
/// swells, 255 at the thickest place of its cell.
pub fn volume_of(image: &Texture, sheet: &Sheet) -> Texture {
    let [width, height] = sheet.cell.map(|side| side.max(1) as usize);
    let stride = image.width as usize;
    let (columns, rows) = (stride / width, image.height as usize / height);
    let mut cells: Vec<usize> = sheet.used_cells().into_iter().map(|it| it as usize).collect();
    cells.retain(|it| *it < columns * rows);
    let row_of = |cell: usize, row: usize| {
        let start = ((cell / columns * height + row) * stride + cell % columns * width) * 4;
        start..start + width * 4
    };
    let made = in_parallel(&cells, |cell| {
        let rows = (0..height).flat_map(|row| image.rgba[row_of(*cell, row)].as_chunks().0);
        let pixels = rows.map(|it: &[u8; 4]| it.map(|byte| f32::from(byte) / 255.0));
        relief_of(&Cell { width, height, pixels: pixels.collect() }, sheet.smooth, sheet.volume)
    });
    let mut rgba = FLAT.repeat(stride * image.height as usize);
    for (cell, relief) in cells.iter().zip(&made) {
        for (row, line) in relief.chunks_exact(width * 4).enumerate() {
            rgba[row_of(*cell, row)].copy_from_slice(line);
        }
    }
    Texture { width: image.width, height: image.height, rgba }
}

/// One drawing of a sheet, with numbers from 0 to 1.
struct Cell {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

impl Cell {
    /// Its colour over the average one, so that the outline is no change of colour, and how much
    /// of it is drawn, in a grid that may be smaller.
    fn reduced(&self, width: usize, height: usize) -> [Grid; 4] {
        let mut sum = [0.0_f32; 4];
        for pixel in &self.pixels {
            (0..3).for_each(|it| sum[it] += pixel[it] * pixel[3]);
            sum[3] += pixel[3];
        }
        let average = [0, 1, 2].map(|it| sum[it] / sum[3].max(1.0));
        let mut grids = [0; 4].map(|_| Vec::with_capacity(width * height));
        for y in 0..height {
            let rows = y * self.height / height..((y + 1) * self.height).div_ceil(height);
            for x in 0..width {
                let columns = x * self.width / width..((x + 1) * self.width).div_ceil(width);
                let count = (rows.len() * columns.len()) as f32;
                let mut sum = [0.0_f32; 4];
                for row in rows.clone() {
                    let start = row * self.width;
                    for pixel in &self.pixels[start + columns.start..start + columns.end] {
                        let [.., cover] = *pixel;
                        for it in 0..3 {
                            sum[it] += pixel[it] * cover + average[it] * (1.0 - cover);
                        }
                        sum[3] += cover;
                    }
                }
                (0..4).for_each(|it| grids[it].push(sum[it] / count));
            }
        }
        grids.map(|at| Grid { width, height, at })
    }
}

/// How light a colour looks.
fn light_of([red, green, blue, _]: &[Grid; 4]) -> Grid {
    let parts = red.at.iter().zip(&green.at).zip(&blue.at);
    let at = parts.map(|((red, green), blue)| red * 0.3 + green * 0.59 + blue * 0.11).collect();
    Grid { at, ..*red }
}

/// Numbers in rows from top to bottom.
struct Grid {
    width: usize,
    height: usize,
    at: Vec<f32>,
}

impl Grid {
    fn new(width: usize, height: usize, value: impl Fn(usize, usize) -> f32) -> Self {
        let mut at = Vec::with_capacity(width * height);
        for y in 0..height {
            at.extend((0..width).map(|x| value(x, y)));
        }
        Self { width, height, at }
    }

    /// The one at a place or, outside, the nearest one.
    fn get(&self, x: isize, y: isize) -> f32 {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        self.at[y * self.width + x]
    }

    /// Mixed from the four around a place.
    fn between(&self, x: f32, y: f32) -> f32 {
        let (left, top) = (x.floor(), y.floor());
        let (right, down) = (x - left, y - top);
        let (left, top) = (left as isize, top as isize);
        let row = |y| self.get(left, y) * (1.0 - right) + self.get(left + 1, y) * right;
        row(top) * (1.0 - down) + row(top + 1) * down
    }

    /// The average of the square of `around` places to each side, twice, which looks like a blur.
    fn blurred(&self, around: usize) -> Self {
        let mut grid = Self { at: self.at.clone(), ..*self };
        if around > 0 {
            for _ in 0..2 {
                grid = grid.averaged_across(around).averaged_down(around);
            }
        }
        grid
    }

    fn averaged_across(&self, around: usize) -> Self {
        let (reach, share) = (around as isize, 1.0 / (2 * around + 1) as f32);
        let mut at = Vec::with_capacity(self.at.len());
        for y in 0..self.height as isize {
            let mut sum: f32 = (-reach..=reach).map(|x| self.get(x, y)).sum();
            for x in 0..self.width as isize {
                at.push(sum * share);
                sum += self.get(x + reach + 1, y) - self.get(x - reach, y);
            }
        }
        Self { at, ..*self }
    }

    fn averaged_down(&self, around: usize) -> Self {
        let share = 1.0 / (2 * around + 1) as f32;
        let row = |y: usize| {
            let start = y.min(self.height - 1) * self.width;
            &self.at[start..start + self.width]
        };
        let mut sums: Vec<f32> = row(0).iter().map(|it| it * (around + 1) as f32).collect();
        for y in 1..=around {
            sums.iter_mut().zip(row(y)).for_each(|(sum, it)| *sum += it);
        }
        let mut at = Vec::with_capacity(self.at.len());
        for y in 0..self.height {
            at.extend(sums.iter().map(|it| it * share));
            let steps = row(y + around + 1).iter().zip(row(y.saturating_sub(around)));
            sums.iter_mut().zip(steps).for_each(|(sum, (next, last))| *sum += next - last);
        }
        Self { at, ..*self }
    }
}

/// The pixels of the relief of a drawing.
fn relief_of(cell: &Cell, is_smooth: bool, volume: f32) -> Vec<u8> {
    let (width, height) = (cell.width, cell.height);
    let mut colors = cell.reduced(width, height);
    if !is_smooth {
        // As it is drawn: each pixel whole or not at all.
        colors[3].at.iter_mut().for_each(|it| *it = f32::from(u8::from(*it >= 0.5)));
    }
    let cover = &colors[3];
    if cover.at.iter().all(|it| *it < 0.5) {
        return FLAT.repeat(width * height);
    }
    let body = body_of(cell, &colors);
    let grain = grain_of(cover, &light_of(&colors), is_smooth);
    let raised = body.at.iter().zip(&grain.at).map(|(body, grain)| body + grain).collect();
    let raised = Grid { at: raised, ..body };
    let highest = body.at.iter().fold(0.001_f32, |most, it| most.max(*it));
    let strength = if is_smooth { volume } else { volume * PIXELS_STRONGER };

    let mut relief = Vec::with_capacity(width * height * 4);
    for (index, body) in body.at.iter().enumerate() {
        let (x, y) = ((index % width) as isize, (index / width) as isize);
        let here = raised.at[index];
        // Beside a clear pixel it goes down half of its height, whatever is there. The sides of the
        // cell are no outline: a tile goes on in the next one.
        let beside = |x, y| if cover.get(x, y) < 0.5 { here * 0.5 } else { raised.get(x, y) };
        let across = (beside(x + 1, y) - beside(x - 1, y)) * 0.5 * strength;
        let down = (beside(x, y + 1) - beside(x, y - 1)) * 0.5 * strength;
        let limit = 1.0 / (1.0 + (across * across + down * down).sqrt() / STEEPEST);
        let (across, down) = (across * limit, down * limit);
        let long = (across * across + down * down + 1.0).sqrt();
        let byte = |part: f32| ((part / long * 0.5 + 0.5) * 255.0).round() as u8;
        relief.extend([
            byte(-across),
            byte(down),
            byte(1.0),
            (body / highest * 255.0).round() as u8,
        ]);
    }
    relief
}

/// How much the drawing swells at each pixel, in pixels.
fn body_of(cell: &Cell, colors: &[Grid; 4]) -> Grid {
    let (width, height) = (cell.width, cell.height);
    let long = width.max(height);
    if long <= BODY_SIDE {
        return swollen(colors);
    }
    let [columns, rows] = [width, height].map(|side| (side * BODY_SIDE / long).max(1));
    let small = swollen(&cell.reduced(columns, rows));
    let scale = long as f32 / BODY_SIDE as f32;
    let [across, down] =
        [(columns, width), (rows, height)].map(|(few, many)| few as f32 / many as f32);
    let whole = Grid::new(width, height, |x, y| {
        let [x, y] = [(x, across), (y, down)].map(|(it, share)| (it as f32 + 0.5) * share - 0.5);
        small.between(x, y) * scale
    });
    // Without the corners of the small grid.
    whole.blurred((scale * 0.7).round() as usize)
}

/// The body in the places of a grid: a skin that is pushed from behind and held at the outline, at
/// edges and at dark lines. The square root makes its sides round.
fn swollen(colors: &[Grid; 4]) -> Grid {
    let cover = &colors[3];
    let (columns, rows) = (cover.width, cover.height);
    let hold = hold_of(colors);
    let mut body = Grid::new(columns, rows, |_, _| 0.0);
    for round in 0..ROUNDS {
        // Half of the places in each round, like the squares of a chess board.
        for y in 0..rows {
            for x in ((y + round) % 2..columns).step_by(2) {
                let at = y * columns + x;
                if cover.at[at] < LEAST_COVER {
                    continue;
                }
                let (mut sum, mut count) = (0.0, 0.0);
                let mut add = |is_there, near: usize| {
                    if is_there {
                        sum += body.at[near];
                        count += 1.0;
                    }
                };
                add(x > 0, at.saturating_sub(1));
                add(x + 1 < columns, at + 1);
                add(y > 0, at.saturating_sub(columns));
                add(y + 1 < rows, at + columns);
                let wanted = (1.0 + sum) / (count + hold.at[at]);
                body.at[at] = (body.at[at] + (wanted - body.at[at]) * PUSH).max(0.0);
            }
        }
    }
    body.at.iter_mut().for_each(|it| *it = it.sqrt());
    body
}

/// What holds the body down at each place.
fn hold_of(colors: &[Grid; 4]) -> Grid {
    let cover = &colors[3];
    let thick = (shortest_side(cover) as f32 * THICKNESS).max(1.5);
    let light = light_of(colors);
    let around = light.blurred((thick * 0.2).round().max(1.0) as usize);
    Grid::new(cover.width, cover.height, |x, y| {
        let at = y * cover.width + x;
        let (x, y) = (x as isize, y as isize);
        let change = |it: &Grid| {
            let across = it.get(x + 1, y) - it.get(x - 1, y);
            let down = it.get(x, y + 1) - it.get(x, y - 1);
            across * across + down * down
        };
        let change = colors[..3].iter().map(change).sum::<f32>() / 3.0;
        let edge = change / (change + EDGE * EDGE);
        let darker = (around.at[at] - light.at[at]) / around.at[at].max(LEAST_LIGHT);
        let line = (darker - 0.15).max(0.0);
        let clear = (1.0 - cover.at[at]) / cover.at[at].max(LEAST_COVER);
        1.0 / (thick * thick)
            + (edge * edge * EDGE_HOLD + line * LINE_HOLD) / thick
            + clear * CLEAR_HOLD
    })
}

/// The shortest side of the box around what is drawn, in places.
fn shortest_side(cover: &Grid) -> usize {
    let [mut left, mut right, mut top, mut bottom] = [usize::MAX, 0, usize::MAX, 0];
    for (index, _) in cover.at.iter().enumerate().filter(|(_, it)| **it >= LEAST_COVER) {
        let (x, y) = (index % cover.width, index / cover.width);
        (left, right) = (left.min(x), right.max(x + 1));
        (top, bottom) = (top.min(y), bottom.max(y + 1));
    }
    right.saturating_sub(left).min(bottom.saturating_sub(top)).max(1)
}

/// How much each pixel stands out for being lighter than its surroundings, in pixels.
fn grain_of(cover: &Grid, light: &Grid, is_smooth: bool) -> Grid {
    let side = light.width.min(light.height) as f32;
    // The noise of a painted drawing is no relief.
    let noise = if is_smooth { side / 400.0 } else { 0.0 };
    let light = light.blurred(noise.round() as usize);
    let sizes = if is_smooth { [side / 120.0, side / 40.0] } else { [1.0, 3.0] };
    let mut grain = vec![0.0; light.at.len()];
    for size in sizes.map(|it| it.round().max(1.0)) {
        let around = light.blurred(size as usize);
        for ((it, light), around) in grain.iter_mut().zip(&light.at).zip(&around.at) {
            let part = (light - around) / around.max(LEAST_LIGHT);
            // Large differences count less: a white dot is not a needle.
            *it += part / (1.0 + part.abs() * 1.5) * size;
        }
    }
    grain.iter_mut().zip(&cover.at).for_each(|(it, cover)| *it *= cover);
    Grid { at: grain, ..light }
}

#[cfg(test)]
#[path = "volume_tests.rs"]
mod tests;
