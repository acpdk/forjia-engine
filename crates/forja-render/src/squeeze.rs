use forja_assets::Content;

use crate::mistakes::wait_for;

const BYTES_PER_BLOCK: u32 = 16;
const PIXELS_PER_BLOCK: u32 = 4;
/// A texture with both sides below this takes little, and is often made of few exact colours.
const LEAST_SIDE: u32 = 512;
/// Side of the group of blocks that the shader compresses together.
const GROUP: u32 = 8;

/// Compresses textures in the graphics card to a quarter, in formats that it reads as they are.
pub(crate) struct Squeezer {
    colors: wgpu::ComputePipeline,
    relief: wgpu::ComputePipeline,
}

impl Squeezer {
    /// `None` when the device cannot read compressed textures.
    pub(crate) fn new(device: &wgpu::Device) -> Option<Self> {
        if !device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {
            return None;
        }
        let module = device.create_shader_module(wgpu::include_wgsl!("squeeze.wgsl"));
        let pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("squeeze"),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Some(Self { colors: pipeline("colors"), relief: pipeline("relief") })
    }

    /// `texture` with all its smaller copies, compressed. `None` when it is small or its sides are
    /// not whole blocks, as the formats ask.
    pub(crate) fn squeeze(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        content: Content,
    ) -> Option<wgpu::Texture> {
        let is_whole = |side: u32| side.is_multiple_of(PIXELS_PER_BLOCK);
        let (width, height) = (texture.width(), texture.height());
        if width.max(height) < LEAST_SIDE || !is_whole(width) || !is_whole(height) {
            return None;
        }
        let (pipeline, format) = match content {
            Content::Color => (&self.colors, wgpu::TextureFormat::Bc7RgbaUnormSrgb),
            Content::Numbers => (&self.colors, wgpu::TextureFormat::Bc7RgbaUnorm),
            Content::Relief => (&self.relief, wgpu::TextureFormat::Bc5RgUnorm),
        };
        let squeezed = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("squeezed texture"),
            size: texture.size(),
            mip_level_count: texture.mip_level_count(),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        for level in 0..texture.mip_level_count() {
            squeeze_level(device, &mut encoder, pipeline, (texture, &squeezed), level);
        }
        let done = queue.submit([encoder.finish()]);
        // The whole one leaves before the next arrives, or all of them would be there at once.
        wait_for(device, done).ok().map(|()| squeezed)
    }
}

fn squeeze_level(
    device: &wgpu::Device,
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::ComputePipeline,
    (from, to): (&wgpu::Texture, &wgpu::Texture),
    level: u32,
) {
    // Whole blocks, also where the copy is smaller than one.
    let size = from.size().mip_level_size(level, wgpu::TextureDimension::D2);
    let [columns, rows] =
        [size.width, size.height].map(|side| side.max(1).div_ceil(PIXELS_PER_BLOCK));
    let bytes_per_row = columns
        .saturating_mul(BYTES_PER_BLOCK)
        .next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let blocks = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("squeezed blocks"),
        size: u64::from(bytes_per_row).saturating_mul(u64::from(rows)),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    // The bytes as they are, also of colours.
    let pixels = from.create_view(&wgpu::TextureViewDescriptor {
        format: Some(wgpu::TextureFormat::Rgba8Unorm),
        base_mip_level: level,
        mip_level_count: Some(1),
        ..Default::default()
    });
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("squeeze"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&pixels),
            },
            wgpu::BindGroupEntry { binding: 1, resource: blocks.as_entire_binding() },
        ],
    });
    let mut pass = encoder.begin_compute_pass(&Default::default());
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bindings, &[]);
    pass.dispatch_workgroups(columns.div_ceil(GROUP), rows.div_ceil(GROUP), 1);
    drop(pass);
    encoder.copy_buffer_to_texture(
        wgpu::TexelCopyBufferInfo {
            buffer: &blocks,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::TexelCopyTextureInfo { mip_level: level, ..to.as_image_copy() },
        wgpu::Extent3d {
            width: columns.saturating_mul(PIXELS_PER_BLOCK),
            height: rows.saturating_mul(PIXELS_PER_BLOCK),
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use forja_assets::Texture;

    use super::*;
    use crate::mipmaps::{Kind, Mipmaps};
    use crate::turns::Turn;

    /// The driver of the tests reads compressed textures; `None` on a device that does not.
    fn open() -> Option<(Turn, wgpu::Device, wgpu::Queue)> {
        let turn = Turn::to_open();
        let instance = wgpu::Instance::default();
        let adapter = instance.request_adapter(&Default::default());
        let adapter = pollster::block_on(adapter).unwrap();
        let required_features = wgpu::Features::TEXTURE_COMPRESSION_BC;
        if !adapter.features().contains(required_features) {
            return None;
        }
        let descriptor = wgpu::DeviceDescriptor { required_features, ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor)).unwrap();
        Some((turn, device, queue))
    }

    /// The numbers from 0 to 255 that a shader reads from a level of `texture`.
    fn read(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        level: u32,
    ) -> Vec<[f32; 4]> {
        let source = "
            @group(0) @binding(0) var image: texture_2d<f32>;
            @group(0) @binding(1) var<storage, read_write> numbers: array<vec4f>;
            @compute @workgroup_size(1)
            fn main(@builtin(global_invocation_id) at: vec3u) {
                let width = textureDimensions(image).x;
                numbers[at.y * width + at.x] = textureLoad(image, at.xy, 0) * 255;
            }";
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: None,
            compilation_options: Default::default(),
            cache: None,
        });
        let size = texture.size().mip_level_size(level, wgpu::TextureDimension::D2);
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: u64::from(size.width * size.height) * 16,
                usage,
                mapped_at_creation: false,
            })
        };
        let numbers = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let copied = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: level,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry { binding: 1, resource: numbers.as_entire_binding() },
            ],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups(size.width, size.height, 1);
        drop(pass);
        encoder.copy_buffer_to_buffer(&numbers, 0, &copied, 0, None);
        queue.submit([encoder.finish()]);
        copied.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = copied.slice(..).get_mapped_range().unwrap().to_vec();
        let (numbers, _) = bytes.as_chunks::<4>();
        let numbers: Vec<_> = numbers.iter().map(|it| f32::from_le_bytes(*it)).collect();
        numbers.as_chunks().0.to_vec()
    }

    /// Like the bark of a tree: soft waves of one colour with some grain.
    fn bark(width: u32, height: u32) -> Texture {
        let pixel = |x: u32, y: u32| {
            // Up and down from 0 to 1.
            let wave = |by: u32| ((x + 3 * y) % (2 * by)).abs_diff(by) as f32 / by as f32;
            let grain = ((x * 7919 + y * 104_729) % 13) as f32;
            let light = 40.0 + 120.0 * wave(97) + 40.0 * wave(23) + grain;
            [light, light * 0.7, light * 0.4, 255.0].map(|it| it as u8)
        };
        let rows = (0..height).flat_map(|y| (0..width).flat_map(move |x| pixel(x, y)));
        Texture { width, height, rgba: rows.collect() }
    }

    /// The most that any number of a level changes.
    fn worst(before: &[[f32; 4]], after: &[[f32; 4]]) -> f32 {
        assert_eq!(before.len(), after.len());
        let numbers = before.iter().flatten().zip(after.iter().flatten());
        numbers.map(|(before, after)| (before - after).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn a_compressed_texture_looks_the_same_at_every_size() {
        let Some((_turn, device, queue)) = open() else { return };
        let squeezer = Squeezer::new(&device).unwrap();
        // Its last copies are narrower than a block.
        let whole = Mipmaps::new(&device).upload(&device, &queue, &bark(512, 128), Kind::Data);
        let squeezed = squeezer.squeeze(&device, &queue, &whole, Content::Numbers).unwrap();
        assert_eq!(squeezed.mip_level_count(), 10);
        for level in 0..10 {
            let [before, after] = [&whole, &squeezed].map(|it| read(&device, &queue, it, level));
            let worst = worst(&before, &after);
            assert!(worst < 12.0, "copy {level}: {worst}");
        }
    }

    #[test]
    fn small_textures_and_those_without_whole_blocks_keep_their_exact_colours() {
        let Some((_turn, device, queue)) = open() else { return };
        let squeezer = Squeezer::new(&device).unwrap();
        let mipmaps = Mipmaps::new(&device);
        for (width, height, is_squeezed) in [(256, 256, false), (514, 512, false), (4, 512, true)] {
            let whole = mipmaps.upload(&device, &queue, &bark(width, height), Kind::Color);
            let squeezed = squeezer.squeeze(&device, &queue, &whole, Content::Color);
            assert_eq!(squeezed.is_some(), is_squeezed, "{width} x {height}");
        }
    }

    #[test]
    fn compressed_relief_is_as_steep_from_far_as_from_near() {
        let Some((_turn, device, queue)) = open() else { return };
        // Every other row leans to one side as (0.8, 0.6) and to the other as (-0.28, 0.96), so
        // from far they lean as their sum, (0.52, 1.56).
        let row =
            |y: u32| if y.is_multiple_of(2) { [230, 128, 204, 255] } else { [92, 128, 250, 255] };
        let rgba = (0..512).flat_map(|y| (0..512).flat_map(move |_| row(y))).collect();
        let relief = Texture { width: 512, height: 512, rgba };
        let whole = Mipmaps::new(&device).upload(&device, &queue, &relief, Kind::Data);
        let squeezer = Squeezer::new(&device).unwrap();
        let squeezed = squeezer.squeeze(&device, &queue, &whole, Content::Relief).unwrap();
        let near = read(&device, &queue, &squeezed, 0);
        assert!((near[0][0] - 230.0).abs() < 1.5 && (near[512][0] - 92.0).abs() < 1.5);
        for level in 1..10 {
            let [x, y, ..] = read(&device, &queue, &squeezed, level)[0];
            let lean = (x / 127.5 - 1.0).abs();
            assert!((lean - 0.316).abs() < 0.015, "copy {level}: {lean}");
            assert!((y - 127.5).abs() < 1.5, "copy {level}: {y}");
        }
    }
}
