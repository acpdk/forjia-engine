//! The small textures of the light copy.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, reason = "its sizes are fixed")]

use std::sync::Arc;

use forja_assets::{Model, Texture, TextureUse, in_parallel};
use glam::{Vec3, Vec4};

/// Pixels of a side of each one.
const SIDE: u32 = 256;
const LEVELS: u32 = 9;

/// The mean of the numbers of a texture, from 0 to 1, or with `is_color` of the light that they are. 1 without
/// one.
pub(super) fn mean(texture: Option<TextureUse>, model: &Model, is_color: bool) -> [f32; 4] {
    let Some(texture) = texture.and_then(|it| model.textures.get(it.index)) else {
        return [1.0; 4];
    };
    // Some thousands of its pixels say it.
    let step = (texture.rgba.len() / 4 / 4096).max(1) | 1;
    let table = table();
    let mut sum = [0.0; 4];
    let mut count = 0.0;
    for pixel in texture.rgba.as_chunks::<4>().0.iter().step_by(step) {
        for (channel, (sum, it)) in sum.iter_mut().zip(pixel).enumerate() {
            let is_light = is_color && channel < 3;
            *sum += if is_light { table[usize::from(*it)] } else { f32::from(*it) / 255.0 };
        }
        count += 1.0;
    }
    sum.map(|it| it / count)
}

fn linear(it: f32) -> f32 {
    it * (it * (it * 0.305_306_01 + 0.682_171_1) + 0.012_522_878)
}

fn encoded(it: Vec4, table: &[f32]) -> [u8; 4] {
    // The first number of the table that is not less, or the one before when that is nearer.
    let one = |it: f32| {
        let after = table.partition_point(|other| *other < it).clamp(1, 255);
        let is_before = it - table[after - 1] < table[after] - it;
        (if is_before { after - 1 } else { after }) as u8
    };
    [one(it.x), one(it.y), one(it.z), (it.w * 255.0).round() as u8]
}

/// The light of each number from 0 to 255.
fn table() -> Vec<f32> {
    (0..=255).map(|it| linear(it as f32 / 255.0)).collect()
}

/// A texture in [`SIDE`] pixels, and its smaller copies.
fn levels_of(texture: &Texture) -> Vec<Vec<Vec4>> {
    let table = table();
    let (width, height) = (texture.width as usize, texture.height as usize);
    let side = SIDE as usize;
    let read = |x: usize, y: usize| {
        let at = (y * width + x) * 4;
        let [red, green, blue, alpha] = [0, 1, 2, 3].map(|it| texture.rgba[at + it]);
        let color = [red, green, blue].map(|it| table[usize::from(it)]);
        Vec3::from(color).extend(f32::from(alpha) / 255.0)
    };
    let part = |at: usize, size: usize| {
        let start = at * size / side;
        start..((at + 1) * size / side).max(start + 1)
    };
    let mut finest = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let (rows, columns) = (part(y, height), part(x, width));
            let count = (rows.len() * columns.len()) as f32;
            let sum: Vec4 = rows
                .flat_map(|y| columns.clone().map(move |x| (x, y)))
                .map(|(x, y)| read(x, y))
                .sum();
            finest.push(sum / count);
        }
    }
    let mut levels = vec![finest];
    let mut side = side;
    while side > 1 {
        let last = &levels[levels.len() - 1];
        let half = side / 2;
        let join = |it: usize| {
            let (x, y) = (it % half * 2, it / half * 2);
            (last[y * side + x]
                + last[y * side + x + 1]
                + last[(y + 1) * side + x]
                + last[(y + 1) * side + x + 1])
                / 4.0
        };
        let next = (0..half * half).map(join).collect();
        levels.push(next);
        side = half;
    }
    levels
}

/// One layer for each of `textures`.
pub(super) fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    textures: &[Arc<Texture>],
) -> wgpu::TextureView {
    // One layer alone would not be a list in some systems.
    let layers = textures.len().max(2) as u32;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("small world"),
        size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: layers },
        mip_level_count: LEVELS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let table = table();
    // Some at once, because each one takes a megabyte until it is there.
    let small = textures.chunks(16).flat_map(|some| in_parallel(some, |it| levels_of(it)));
    for (layer, levels) in (0..).zip(small) {
        for (level, pixels) in (0..).zip(levels) {
            let side = SIDE >> level;
            let bytes: Vec<u8> = pixels.iter().flat_map(|it| encoded(*it, &table)).collect();
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer },
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 4),
                    rows_per_image: Some(side),
                },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            );
        }
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}
