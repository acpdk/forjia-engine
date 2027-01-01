use forja_assets::Content;

use crate::mistakes::wait_for;

const BYTES_PER_BLOCK: u32 = 16;
const PIXELS_PER_BLOCK: u32 = 4;
/// A texture with both sides below this takes little, and is often made of few exact colours.
const LEAST_SIDE: u32 = 512;
/// Side of the group of blocks that the shader compresses together.
const GROUP: u32 = 8;

/// Every format it can compress to. A device reads some of them, or none.
pub(crate) const FEATURES: wgpu::Features = wgpu::Features::TEXTURE_COMPRESSION_BC
    .union(wgpu::Features::TEXTURE_COMPRESSION_ASTC)
    .union(wgpu::Features::TEXTURE_COMPRESSION_ETC2);

/// Compresses textures in the graphics card to a quarter, in formats that it reads as they are.
pub(crate) struct Squeezer {
    colors: Option<Colors>,
    relief: Option<Relief>,
}

struct Colors {
    pipeline: wgpu::ComputePipeline,
    colors: wgpu::TextureFormat,
    numbers: wgpu::TextureFormat,
}

struct Relief {
    pipeline: wgpu::ComputePipeline,
    format: wgpu::TextureFormat,
}

impl Squeezer {
    /// What the device cannot read compressed stays whole.
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let has = |feature| device.features().contains(feature);
        // The formats of computers go first where there are both, so all computers use the same.
        if has(wgpu::Features::TEXTURE_COMPRESSION_BC) {
            let source =
                concat!(include_str!("squeeze.wgsl"), include_str!("squeeze_computer.wgsl"));
            return Self {
                colors: Some(Colors {
                    pipeline: prepare(device, source, "colors"),
                    colors: wgpu::TextureFormat::Bc7RgbaUnormSrgb,
                    numbers: wgpu::TextureFormat::Bc7RgbaUnorm,
                }),
                relief: Some(Relief {
                    pipeline: prepare(device, source, "relief"),
                    format: wgpu::TextureFormat::Bc5RgUnorm,
                }),
            };
        }
        let source = concat!(include_str!("squeeze.wgsl"), include_str!("squeeze_phone.wgsl"));
        let astc = |channel| wgpu::TextureFormat::Astc { block: wgpu::AstcBlock::B4x4, channel };
        Self {
            colors: has(wgpu::Features::TEXTURE_COMPRESSION_ASTC).then(|| Colors {
                pipeline: prepare(device, source, "colors"),
                colors: astc(wgpu::AstcChannel::UnormSrgb),
                numbers: astc(wgpu::AstcChannel::Unorm),
            }),
            relief: has(wgpu::Features::TEXTURE_COMPRESSION_ETC2).then(|| Relief {
                pipeline: prepare(device, source, "relief"),
                format: wgpu::TextureFormat::EacRg11Unorm,
            }),
        }
    }

    /// `texture` with all its smaller copies, compressed. `None` when the device does not read it so, when it is
    /// small or when its sides are not whole blocks, as the formats ask.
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
            Content::Color => self.colors.as_ref().map(|it| (&it.pipeline, it.colors))?,
            Content::Numbers => self.colors.as_ref().map(|it| (&it.pipeline, it.numbers))?,
            Content::Relief => self.relief.as_ref().map(|it| (&it.pipeline, it.format))?,
        };
        let squeezed = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("squeezed texture"),
            size: texture.size(),
            mip_level_count: texture.mip_level_count(),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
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

fn prepare(device: &wgpu::Device, source: &str, entry: &str) -> wgpu::ComputePipeline {
    let module = crate::log_made::module(device, wgpu::ShaderModuleDescriptor {
        label: Some("squeeze"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    crate::log_made::compute(device, &wgpu::ComputePipelineDescriptor {
        label: Some("squeeze"),
        layout: None,
        module: &module,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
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
pub(crate) mod tests {
    use forja_assets::Texture;

    use super::*;
    use crate::mipmaps::{Kind, Mipmaps};
    use crate::turns::Turn;

    const COMPUTER: wgpu::Features = wgpu::Features::TEXTURE_COMPRESSION_BC;
    const PHONE: wgpu::Features =
        wgpu::Features::TEXTURE_COMPRESSION_ASTC.union(wgpu::Features::TEXTURE_COMPRESSION_ETC2);

    /// Does `check` with the formats of computers and with those of phones. The driver of most tests
    /// only reads the first ones; that of Chrome, which `ci.sh web` uses, reads both.
    pub(crate) fn with_each(check: impl Fn(&wgpu::Device, &wgpu::Queue)) {
        for formats in [COMPUTER, PHONE] {
            if let Some((_turn, device, queue)) = open(formats) {
                check(&device, &queue);
            }
        }
    }

    #[test]
    #[ignore = "needs the driver of Chrome: sh scripts/ci.sh web"]
    fn the_driver_of_these_tests_reads_the_textures_of_phones() {
        assert!(open(PHONE).is_some());
    }

    /// A device that only reads `required_features`, or `None` if it cannot.
    fn open(required_features: wgpu::Features) -> Option<(Turn, wgpu::Device, wgpu::Queue)> {
        let turn = Turn::to_open();
        let instance = wgpu::Instance::default();
        let adapter = instance.request_adapter(&Default::default());
        let adapter = pollster::block_on(adapter).unwrap();
        if !adapter.features().contains(required_features) {
            return None;
        }
        let descriptor = wgpu::DeviceDescriptor { required_features, ..Default::default() };
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor)).unwrap();
        Some((turn, device, queue))
    }

    /// The numbers from 0 to 255 that a shader reads from a level and a layer of `texture`. It draws them, because
    /// the software driver of Chrome only reads compressed textures while it draws.
    pub(crate) fn read(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        (level, layer): (u32, u32),
    ) -> Vec<[f32; 4]> {
        let module = crate::log_made::module(device, wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(
                "
                @group(0) @binding(0) var image: texture_2d<f32>;
                @vertex
                fn corner(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
                    return vec4f(f32(index % 2) * 4 - 1, f32(index / 2) * 4 - 1, 0, 1);
                }
                @fragment
                fn pixel(@builtin(position) at: vec4f) -> @location(0) vec4f {
                    return textureLoad(image, vec2u(at.xy), 0) * 255;
                }"
                .into(),
            ),
        });
        let format = wgpu::TextureFormat::Rgba32Float;
        let pipeline = crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let size = wgpu::Extent3d { depth_or_array_layers: 1, ..texture.size() };
        let size = size.mip_level_size(level, wgpu::TextureDimension::D2);
        let drawn = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2),
            base_mip_level: level,
            mip_level_count: Some(1),
            base_array_layer: layer,
            array_layer_count: Some(1),
            ..Default::default()
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        let bytes_per_row = (size.width * 16).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let copied = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(bytes_per_row * size.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &drawn.create_view(&Default::default()),
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: None,
        };
        let to = wgpu::TexelCopyBufferInfo { buffer: &copied, layout };
        encoder.copy_texture_to_buffer(drawn.as_image_copy(), to, size);
        queue.submit([encoder.finish()]);
        copied.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = copied.slice(..).get_mapped_range().unwrap().to_vec();
        let rows = bytes.chunks_exact(bytes_per_row as usize);
        let pixels = rows.flat_map(|row| row.as_chunks::<16>().0.iter().take(size.width as usize));
        let number = |pixel: &[u8; 16], at: usize| f32::from_le_bytes(pixel.as_chunks().0[at]);
        pixels.map(|pixel| [0, 1, 2, 3].map(|at| number(pixel, at))).collect()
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
    pub(crate) fn worst(before: &[[f32; 4]], after: &[[f32; 4]]) -> f32 {
        assert_eq!(before.len(), after.len());
        let numbers = before.iter().flatten().zip(after.iter().flatten());
        numbers.map(|(before, after)| (before - after).abs()).fold(0.0, f32::max)
    }

    /// Like stained glass: one colour, with a transparency that changes as the light of the bark does.
    fn glass(width: u32, height: u32) -> Texture {
        let mut texture = bark(width, height);
        for pixel in texture.rgba.as_chunks_mut::<4>().0 {
            *pixel = [200, 60, 90, pixel[0]];
        }
        texture
    }

    #[test]
    fn a_compressed_texture_looks_the_same_at_every_size() {
        with_each(|device, queue| {
            let squeezer = Squeezer::new(device);
            for texture in [bark(512, 128), glass(512, 128)] {
                // Its last copies are narrower than a block.
                let whole =
                    Mipmaps::new(device).upload(device, queue, &texture, (Kind::Data, None));
                let squeezed = squeezer.squeeze(device, queue, &whole, Content::Numbers).unwrap();
                assert_eq!(squeezed.mip_level_count(), 10);
                for level in 0..10 {
                    let [before, after] =
                        [&whole, &squeezed].map(|it| read(device, queue, it, (level, 0)));
                    let worst = worst(&before, &after);
                    assert!(worst < 12.0, "{:?}, copy {level}: {worst}", squeezed.format());
                }
            }
        });
    }

    #[test]
    fn plain_colours_change_by_one_at_most_and_what_is_opaque_stays_so() {
        with_each(|device, queue| {
            // Each block has one colour, and all of them have every number from 0 to 255.
            let pixel = |x: u32, y: u32| {
                let block = x / 4 + y / 4 * 128;
                [block % 256, (block * 7 + 3) % 256, 255 - block % 256, 255].map(|it| it as u8)
            };
            let rgba = (0..64).flat_map(|y| (0..512).flat_map(move |x| pixel(x, y))).collect();
            let plain = Texture { width: 512, height: 64, rgba };
            let whole = Mipmaps::new(device).upload(device, queue, &plain, (Kind::Data, None));
            let squeezer = Squeezer::new(device);
            let squeezed = squeezer.squeeze(device, queue, &whole, Content::Numbers).unwrap();
            let [before, after] = [&whole, &squeezed].map(|it| read(device, queue, it, (0, 0)));
            let worst = worst(&before, &after);
            assert!(worst < 1.01, "{:?}: {worst}", squeezed.format());
            assert!(after.iter().all(|it| it[3] == 255.0));
        });
    }

    #[test]
    fn small_textures_and_those_without_whole_blocks_keep_their_exact_colours() {
        with_each(|device, queue| {
            let squeezer = Squeezer::new(device);
            let mipmaps = Mipmaps::new(device);
            for (width, height, is_squeezed) in
                [(256, 256, false), (514, 512, false), (4, 512, true)]
            {
                let whole =
                    mipmaps.upload(device, queue, &bark(width, height), (Kind::Color, None));
                let squeezed = squeezer.squeeze(device, queue, &whole, Content::Color);
                assert_eq!(squeezed.is_some(), is_squeezed, "{width} x {height}");
            }
        });
    }

    #[test]
    fn a_device_that_reads_no_compressed_texture_keeps_them_whole() {
        let (_turn, device, queue) = open(wgpu::Features::empty()).unwrap();
        let whole =
            Mipmaps::new(&device).upload(&device, &queue, &bark(512, 512), (Kind::Data, None));
        let squeezer = Squeezer::new(&device);
        for content in [Content::Color, Content::Numbers, Content::Relief] {
            assert!(squeezer.squeeze(&device, &queue, &whole, content).is_none());
        }
    }

    #[test]
    fn compressed_relief_is_as_steep_from_far_as_from_near() {
        with_each(|device, queue| {
            // Every other row leans to one side as (0.8, 0.6) and to the other as (-0.28, 0.96), so
            // from far they lean as their sum, (0.52, 1.56).
            let row = |y: u32| {
                if y.is_multiple_of(2) { [230, 128, 204, 255] } else { [92, 128, 250, 255] }
            };
            let rgba = (0..512).flat_map(|y| (0..512).flat_map(move |_| row(y))).collect();
            let relief = Texture { width: 512, height: 512, rgba };
            let whole = Mipmaps::new(device).upload(device, queue, &relief, (Kind::Data, None));
            let squeezed = Squeezer::new(device);
            let squeezed = squeezed.squeeze(device, queue, &whole, Content::Relief).unwrap();
            let near = read(device, queue, &squeezed, (0, 0));
            assert!((near[0][0] - 230.0).abs() < 1.5 && (near[512][0] - 92.0).abs() < 1.5);
            for level in 1..10 {
                let [x, y, ..] = read(device, queue, &squeezed, (level, 0))[0];
                let lean = (x / 127.5 - 1.0).abs();
                assert!((lean - 0.316).abs() < 0.015, "copy {level}: {lean}");
                assert!((y - 127.5).abs() < 1.5, "copy {level}: {y}");
            }
        });
    }
}
