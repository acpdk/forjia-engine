//! How opaque the smaller copies of a texture with holes are, so that leaves do not vanish from far.
//!
//! A leaf is drawn where its opacity reaches a limit, and has a hole elsewhere. A smaller copy
//! averages the leaf with the air around it, and soon no pixel reaches the limit. To multiply a
//! whole copy until as much of it is drawn, as in Ignacio Castaño, "Computing Alpha Mipmaps", 2010,
//! makes large leaves grow and thin ones vanish. So here each pixel is corrected until the zone
//! around it draws what it draws in the large texture, as the graphics card reads it: between pixels
//! and between two copies. A copy too small for its leaves is not made, nor those after it.
// The numbers that go around come from the size of the texture, and each row has as many as its width.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use forja_assets::Texture;

const OPAQUE: f32 = 255.0;
/// How much of what is drawn may be in another zone in the smallest copy.
const MOST_WRONG: f32 = 0.04;
/// Zones that draw less than the first share, or more than the second, say little of the shape of leaves.
const RAGGED: std::ops::Range<f32> = 0.02..0.9;
/// How many times each copy is corrected. More change little.
const TURNS: u8 = 6;
/// Places of each side of a pixel where a copy is read, and distances between two copies.
const PLACES: usize = 4;
/// How much each of 5 pixels in a row counts in the zone around the third.
const ZONE: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];

/// The opacity of each pixel of one smaller copy, from 0 to 255.
#[derive(Debug)]
pub(crate) struct Opacity {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bytes: Vec<u8>,
}

/// A number from 0 to 1 for each pixel of one copy.
#[derive(Clone)]
struct Copy {
    width: usize,
    height: usize,
    of: Vec<f32>,
}

/// The opacity of the smaller copies of `texture`, from large to small, when it has holes below
/// `cutoff`. There are only as many as keep its leaves.
pub(crate) fn opacities(texture: &Texture, cutoff: f32) -> Vec<Opacity> {
    let mut drawn = Copy::drawn_in(texture, cutoff);
    let mut kept = Vec::new();
    while drawn.width > 1 || drawn.height > 1 {
        drawn = drawn.half();
        if !drawn.keeps_leaves() {
            break;
        }
        kept.push(drawn.clone());
    }
    // From small to large, because each one is mixed with the next.
    let mut next: Option<Copy> = None;
    let mut opacities = Vec::with_capacity(kept.len());
    for drawn in kept.iter().rev() {
        let opacity = drawn.opacity(cutoff, next.as_ref());
        opacities.push(opacity.to_bytes());
        next = Some(opacity);
    }
    opacities.reverse();
    opacities
}

/// The bytes of `texture`, where each clear pixel has the mean colour of what it touches, or of the
/// whole texture. Its own is often black, and would be seen at the edges of the leaves.
pub(crate) fn with_colored_holes(texture: &Texture) -> Vec<u8> {
    let (width, height) = (texture.width as usize, texture.height as usize);
    let pixels = texture.rgba.as_chunks::<4>().0;
    let everywhere = mean_color(pixels.iter());
    let mut rgba = texture.rgba.clone();
    for (at, it) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate().filter(|(_, it)| it[3] == 0)
    {
        let columns = (at % width).saturating_sub(1)..(at % width + 2).min(width);
        let rows = (at / width).saturating_sub(1)..(at / width + 2).min(height);
        let beside = rows.flat_map(|y| &pixels[y * width..][columns.clone()]);
        if let Some([r, g, b]) = mean_color(beside).or(everywhere) {
            *it = [r, g, b, 0];
        }
    }
    rgba
}

/// The mean of some colours, each counted by its opacity, or nothing if all are clear.
fn mean_color<'a>(pixels: impl Iterator<Item = &'a [u8; 4]>) -> Option<[u8; 3]> {
    let mut sum = [0_u64; 4];
    for [r, g, b, opacity] in pixels {
        for (sum, it) in sum.iter_mut().zip([*r, *g, *b, 1]) {
            *sum += u64::from(it) * u64::from(*opacity);
        }
    }
    let [r, g, b, whole] = sum;
    (whole > 0).then(|| [r, g, b].map(|it| (it / whole) as u8))
}

impl Copy {
    /// 1 in each pixel of `texture` that is drawn, and 0 in its holes.
    fn drawn_in(texture: &Texture, cutoff: f32) -> Self {
        let is_drawn = |it: &[u8; 4]| f32::from(u8::from(f32::from(it[3]) >= cutoff * OPAQUE));
        let of = texture.rgba.as_chunks::<4>().0.iter().map(is_drawn).collect();
        Self { width: texture.width as usize, height: texture.height as usize, of }
    }

    /// The next copy, as `mipmap.wgsl` makes it.
    fn half(&self) -> Self {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let (columns, rows) = (shares(self.width, width), shares(self.height, height));
        let mut of = Vec::with_capacity(width * height);
        for row in &rows {
            for column in &columns {
                let mut sum = 0.0;
                for (y, tall) in row {
                    for (x, wide) in column {
                        sum += self.of[y * self.width + x] * tall * wide;
                    }
                }
                of.push(sum);
            }
        }
        Self { width, height, of }
    }

    /// Whether a copy of this size may draw in each zone about the share that this one says, when
    /// its edges are where a pixel is half full.
    fn keeps_leaves(&self) -> bool {
        let found = self.drawn(0.5, None).by_zone();
        let (mut wrong, mut whole) = (0.0, 0.0);
        for (found, wanted) in found.of.iter().zip(&self.by_zone().of) {
            if RAGGED.contains(wanted) {
                wrong += (found - wanted).abs();
                whole += wanted;
            }
        }
        wrong <= whole * MOST_WRONG
    }

    /// The opacity with which each zone draws the share that this one says, also when the graphics
    /// card mixes it with the `next` copy.
    fn opacity(&self, cutoff: f32, next: Option<&Self>) -> Self {
        let next = next.map(|it| it.enlarged(self.width, self.height));
        let wanted = self.by_zone();
        let mut opacity = self.clone();
        for turn in 0..TURNS {
            let found = opacity.drawn(cutoff, next.as_ref()).by_zone();
            // Each correction is a little smaller, so that it does not go to and fro.
            let speed = 0.8 / (1.0 + f32::from(turn) * 0.15);
            for ((it, found), wanted) in opacity.of.iter_mut().zip(&found.of).zip(&wanted.of) {
                *it = (*it + (wanted - found) * speed).clamp(0.0, 1.0);
            }
        }
        opacity
    }

    /// The share of each pixel that this opacity draws, read between pixels in 16 places of it, a
    /// quarter of them at each distance between this copy and the `next`, which has the same size.
    fn drawn(&self, cutoff: f32, next: Option<&Self>) -> Self {
        let mut of = vec![0.0; self.of.len()];
        let each = 1.0 / (PLACES * PLACES) as f32;
        let from_middle = |place: usize| (place as f32 + 0.5) / PLACES as f32 - 0.5;
        for distance in 0..PLACES {
            let part = (distance as f32 + 0.5) / PLACES as f32;
            let mixed =
                next.map_or_else(|| self.with_edges(), |it| self.mixed(it, part).with_edges());
            for y in 0..PLACES {
                // One place of each row, never one under another.
                let (x, y) = (from_middle((distance + 3 * y) % PLACES), from_middle(y));
                let column = if x < 0.0 { 0 } else { 2 };
                let row = if y < 0.0 { 0 } else { 2 };
                let (x, y) = (x.abs(), y.abs());
                for (at, out) in of.chunks_exact_mut(self.width).enumerate() {
                    let near = &mixed.of[(at + 1) * mixed.width..][..mixed.width];
                    let far = &mixed.of[(at + row) * mixed.width..][..mixed.width];
                    let sides = near[column..].iter().zip(&far[column..]);
                    let middles = near[1..].iter().zip(&far[1..]);
                    for ((out, side), middle) in out.iter_mut().zip(sides).zip(middles) {
                        let near = middle.0 * (1.0 - x) + side.0 * x;
                        let far = middle.1 * (1.0 - x) + side.1 * x;
                        let is_drawn = near * (1.0 - y) + far * y >= cutoff;
                        *out += f32::from(u8::from(is_drawn)) * each;
                    }
                }
            }
        }
        Self { of, ..*self }
    }

    /// This one with `part` of another of the same size.
    fn mixed(&self, other: &Self, part: f32) -> Self {
        let both = self.of.iter().zip(&other.of);
        Self { of: both.map(|(it, other)| it + (other - it) * part).collect(), ..*self }
    }

    /// This one with one more pixel on each side, which is that of the opposite side: textures of
    /// leaves repeat, or have only air there.
    fn with_edges(&self) -> Self {
        let (width, height) = (self.width + 2, self.height + 2);
        let mut of = Vec::with_capacity(width * height);
        for y in 0..height {
            let row = &self.of[(y + self.height - 1) % self.height * self.width..][..self.width];
            of.push(row[self.width - 1]);
            of.extend_from_slice(row);
            of.push(row[0]);
        }
        Self { width, height, of }
    }

    /// The mean of the zone around each pixel.
    fn by_zone(&self) -> Self {
        self.by_column().by_row()
    }

    fn by_row(&self) -> Self {
        let mut of = Vec::with_capacity(self.of.len());
        for row in self.of.chunks_exact(self.width) {
            of.extend((0..self.width).map(|x| {
                let place = |step| (x + 2 * self.width + step - 2) % self.width;
                ZONE.iter().enumerate().map(|(step, part)| row[place(step)] * part).sum::<f32>()
            }));
        }
        Self { of, ..*self }
    }

    fn by_column(&self) -> Self {
        let mut of = vec![0.0; self.of.len()];
        for (y, out) in of.chunks_exact_mut(self.width).enumerate() {
            for (step, part) in ZONE.iter().enumerate() {
                let y = (y + 2 * self.height + step - 2) % self.height;
                for (out, it) in out.iter_mut().zip(&self.of[y * self.width..]) {
                    *out += it * part;
                }
            }
        }
        Self { of, ..*self }
    }

    /// This one read between its pixels at the middle of each pixel of a larger one.
    fn enlarged(&self, width: usize, height: usize) -> Self {
        let edged = self.with_edges();
        let place = |at: usize, from: usize, to: usize| {
            // The edge moves every pixel one place.
            let at = (at as f32 + 0.5) * to as f32 / from as f32 + 0.5;
            (at as usize, at.fract())
        };
        let mut of = Vec::with_capacity(width * height);
        for y in 0..height {
            let (y, down) = place(y, height, self.height);
            for x in 0..width {
                let (x, right) = place(x, width, self.width);
                let row = |y: usize| {
                    let row = &edged.of[y * edged.width..];
                    row[x] * (1.0 - right) + row[x + 1] * right
                };
                of.push(row(y) * (1.0 - down) + row(y + 1) * down);
            }
        }
        Self { width, height, of }
    }

    fn to_bytes(&self) -> Opacity {
        let bytes = self.of.iter().map(|it| (it * OPAQUE).round() as u8).collect();
        Opacity { width: self.width as u32, height: self.height as u32, bytes }
    }
}

/// Which places of a side `from` long each place of one `to` long averages, and how much of each.
fn shares(from: usize, to: usize) -> Vec<Vec<(usize, f32)>> {
    let scale = from as f32 / to as f32;
    let of = |place: usize| {
        let low = place as f32 * scale;
        let high = (low + scale).min(from as f32);
        let covered = |it: usize| (it as f32 + 1.0).min(high) - (it as f32).max(low);
        let places = low as usize..(high.ceil() as usize).min(from);
        places.map(|it| (it, covered(it).max(0.0) / scale)).collect()
    };
    (0..to).map(of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leaves on the left half, each of `size` pixels in the middle of 64 x 64 of air, and nothing on
    /// the right.
    fn leaves(width: u32, height: u32, size: u32) -> Texture {
        let is_leaf = |at: u32| (32 - size / 2..32 - size / 2 + size).contains(&(at % 64));
        let pixels = (0..width * height).flat_map(|it| {
            let (x, y) = (it % width, it / width);
            [80, 120, 40, if x < width / 2 && is_leaf(x) && is_leaf(y) { 255 } else { 0 }]
        });
        Texture { width, height, rgba: pixels.collect() }
    }

    /// The share of the pixels between two columns that a copy draws.
    fn share(copy: &Opacity, cutoff: f32, columns: std::ops::Range<usize>) -> f32 {
        let of = copy.bytes.iter().map(|it| f32::from(*it) / OPAQUE).collect();
        let copy = Copy { width: copy.width as usize, height: copy.height as usize, of };
        let drawn = copy.drawn(cutoff, None);
        let rows = drawn.of.chunks_exact(drawn.width);
        let sum: f32 = rows.map(|row| row[columns.clone()].iter().sum::<f32>()).sum();
        sum / (columns.len() * drawn.height) as f32
    }

    #[test]
    fn each_copy_draws_as_much_as_the_large_one_and_where_it_did() {
        for (width, height) in [(256, 256), (256, 192), (260, 130)] {
            for (size, cutoff) in [(40, 0.5), (21, 0.5), (40, 0.2), (40, 0.8)] {
                let texture = leaves(width, height, size);
                let whole = Copy::drawn_in(&texture, cutoff);
                let wanted = whole.of.iter().sum::<f32>() / whole.of.len() as f32 * 2.0;
                let copies = opacities(&texture, cutoff);
                assert!(!copies.is_empty(), "{size} {cutoff}");
                for copy in copies {
                    let half = copy.width as usize / 2;
                    let found = share(&copy, cutoff, 0..half);
                    let name = format!("{size} {cutoff} {}: {found} of {wanted}", copy.width);
                    assert!((found / wanted - 1.0).abs() < 0.1, "{name}");
                    assert!(share(&copy, cutoff, half + 1..half * 2 - 1) < 0.001, "{name}");
                }
            }
        }
    }

    #[test]
    fn a_clear_pixel_has_the_colour_of_the_leaf_beside_it_or_the_mean_of_all() {
        let row = [[10, 20, 30, 255], [0; 4], [0; 4], [90, 9, 9, 0], [40, 80, 60, 255]];
        let texture = Texture { width: 5, height: 1, rgba: row.concat() };
        let (left, right) = ([10, 20, 30, 0], [40, 80, 60, 0]);
        let wanted = [row[0], left, [25, 50, 45, 0], right, row[4]];
        assert_eq!(with_colored_holes(&texture), wanted.concat());
        let clear = Texture { width: 2, height: 1, rgba: vec![7, 8, 9, 0, 1, 2, 3, 0] };
        assert_eq!(with_colored_holes(&clear), clear.rgba);
    }

    #[test]
    fn there_are_fewer_copies_the_thinner_the_leaves() {
        let count = |size| opacities(&leaves(256, 256, size), 0.5).len();
        let counts = [40, 20, 1].map(count);
        assert!(counts[0] > counts[1] && counts[1] > counts[2], "{counts:?}");
        assert!(counts[0] < 8 && counts[2] == 0, "{counts:?}");
    }

    #[test]
    fn a_texture_without_holes_or_without_anything_stays_as_it_is() {
        for (opacity, (width, height)) in [(0, (8, 8)), (255, (8, 8)), (255, (9, 1)), (0, (1, 1))] {
            let count = (width * height) as usize;
            let whole = Texture { width, height, rgba: [9, 9, 9, opacity].repeat(count) };
            let copies = opacities(&whole, 0.5);
            assert_eq!(copies.len(), width.max(height).ilog2() as usize);
            assert!(copies.iter().all(|it| it.bytes.iter().all(|it| *it == opacity)), "{copies:?}");
        }
    }
}
