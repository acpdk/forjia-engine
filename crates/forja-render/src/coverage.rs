//! How much more opaque the smaller copies of a texture become, so that leaves do not vanish.
//!
//! A leaf is drawn where its opacity reaches a limit, and has a hole elsewhere. A smaller copy
//! averages the leaf with the air around it, and soon no pixel reaches the limit. So the opacity of
//! each copy is multiplied by what makes the same share of its pixels reach it. It is the alpha
//! coverage of Ignacio Castaño, "Computing Alpha Mipmaps", 2010.
// The numbers that go around come from the size of the texture, and each row has as many as its width.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use forja_assets::Texture;

const OPAQUE: f32 = 255.0;

/// The opacity of each pixel of one copy.
struct Copy {
    width: usize,
    height: usize,
    opacity: Vec<u8>,
}

/// What multiplies the opacity of each smaller copy of `texture`, from large to small, when it has
/// holes below `cutoff`.
pub(crate) fn gains(texture: &Texture, cutoff: f32) -> Vec<f32> {
    let opacity: Vec<u8> = texture.rgba.as_chunks::<4>().0.iter().map(|it| it[3]).collect();
    // The first number of 0 to 255 that is drawn.
    let least = (cutoff * OPAQUE).ceil();
    let drawn = opacity.iter().filter(|it| f32::from(**it) >= least).count();
    let share = drawn as f32 / opacity.len().max(1) as f32;
    let (width, height) = (texture.width as usize, texture.height as usize);
    let mut copy = Copy { width, height, opacity };
    let mut gains = Vec::new();
    while copy.width > 1 || copy.height > 1 {
        copy = copy.half();
        let gain = copy.gain(share, least);
        for it in &mut copy.opacity {
            *it = (f32::from(*it) * gain).round() as u8;
        }
        gains.push(gain);
    }
    gains
}

impl Copy {
    /// The next copy, as `mipmap.wgsl` makes it.
    fn half(&self) -> Self {
        let (width, height) = ((self.width / 2).max(1), (self.height / 2).max(1));
        let (columns, rows) = (shares(self.width, width), shares(self.height, height));
        let mut opacity = Vec::with_capacity(width * height);
        for row in &rows {
            for column in &columns {
                let mut sum = 0.0;
                for (y, tall) in row {
                    for (x, wide) in column {
                        sum += f32::from(self.opacity[y * self.width + x]) * tall * wide;
                    }
                }
                opacity.push(sum.round() as u8);
            }
        }
        Self { width, height, opacity }
    }

    /// What makes `share` of its pixels, and at least one if there is any, be `least` or more.
    fn gain(&self, share: f32, least: f32) -> f32 {
        let wanted = (share * self.opacity.len() as f32).round() as usize;
        if share <= 0.0 || share >= 1.0 {
            return 1.0;
        }
        let mut many = [0_usize; 256];
        for it in &self.opacity {
            many[usize::from(*it)] += 1;
        }
        let mut reached = 0;
        for value in (1..many.len()).rev() {
            reached += many[value];
            if reached >= wanted.max(1) {
                // A little above the limit, for what compressing it changes.
                return (least + 1.0).min(OPAQUE) / value as f32;
            }
        }
        1.0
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

    /// Leaves of 5 x 5 pixels, each in the middle of 16 x 16 of air.
    fn leaves(width: u32, height: u32) -> Texture {
        let is_leaf = |at: u32| (6..11).contains(&(at % 16));
        let pixels = (0..width * height).flat_map(|it| {
            let is_leaf = is_leaf(it % width) && is_leaf(it / width);
            [80, 120, 40, if is_leaf { 255 } else { 0 }]
        });
        Texture { width, height, rgba: pixels.collect() }
    }

    #[test]
    fn each_copy_becomes_more_opaque_until_as_much_is_drawn() {
        for (width, height) in [(64, 64), (128, 48), (81, 65)] {
            let gains = gains(&leaves(width, height), 0.5);
            assert_eq!(gains.len(), width.max(height).ilog2() as usize);
            assert!(gains.iter().any(|it| *it > 2.0), "{gains:?}");
            assert!(gains.iter().all(|it| it.is_finite() && *it > 0.0), "{gains:?}");
        }
    }

    #[test]
    fn a_texture_without_holes_or_without_anything_stays_as_it_is() {
        for opacity in [0, 255] {
            let whole = Texture { width: 8, height: 8, rgba: [9, 9, 9, opacity].repeat(64) };
            assert_eq!(gains(&whole, 0.5), [1.0; 3]);
        }
    }
}
