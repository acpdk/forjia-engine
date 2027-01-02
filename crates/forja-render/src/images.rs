use std::collections::{BTreeMap, BTreeSet};

use forja_assets::Texture;
use forja_schema::{Effect, EffectImage, Matter};

use crate::Art;
use crate::art::Shapes;
use crate::flames::{self, HEIGHT, PICTURES, WIDTH};
use crate::mipmaps::{Kind, Mipmaps};

const BYTES_PER_PIXEL: usize = 4;

/// The images of the particles, each cell in a layer of its own so that none shows its neighbours.
pub(crate) struct Images {
    pub(crate) layout: wgpu::BindGroupLayout,
    /// By sheet and animation.
    loaded: BTreeMap<(String, String), Image>,
    none: wgpu::BindGroup,
    flames: Option<Image>,
}

/// An animation in the graphics card.
pub(crate) struct Image {
    bindings: wgpu::BindGroup,
    /// The layer of each step.
    layers: Vec<u32>,
}

impl Images {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("images"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let none = bind(
            device,
            &layout,
            &create_layers(device, [1, 1], 1, wgpu::TextureFormat::Rgba8UnormSrgb),
        );
        Self { layout, loaded: BTreeMap::new(), none, flames: None }
    }

    pub(crate) fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, art: &Art) {
        self.loaded.clear();
        let used: BTreeSet<_> = art.effects.values().filter_map(key_of).collect();
        // Only a game with images waits for it.
        let mipmaps = (!used.is_empty()).then(|| Mipmaps::new(device));
        for (sheet, animation) in used {
            let (Some(mipmaps), Some(art)) = (&mipmaps, art.sheets.get(&sheet)) else { continue };
            let Some(cells) = art.sheet.animations.get(&animation).map(|it| &it.cells) else {
                continue;
            };
            let different: Vec<u32> =
                cells.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
            let format = wgpu::TextureFormat::Rgba8UnormSrgb;
            let texture = create_layers(device, art.sheet.cell, different.len(), format);
            for (layer, cell) in (0..).zip(&different) {
                let whole = mipmaps.upload(
                    device,
                    queue,
                    &cut(art.sheet.cell, &art.image, *cell),
                    (Kind::Color, None),
                );
                copy_layer(device, queue, (&whole, &texture), layer);
            }
            let place = |cell| different.binary_search(cell).unwrap_or_default();
            let layers = cells.iter().map(|it| u32::try_from(place(it)).unwrap_or_default());
            let image =
                Image { bindings: bind(device, &self.layout, &texture), layers: layers.collect() };
            self.loaded.insert((sheet, animation), image);
        }
    }

    /// The pictures of flames, which never change.
    pub(crate) fn load_flames(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        done: &Shapes,
    ) {
        if self.flames.is_some() {
            return;
        }
        let made = done.flames.clone().unwrap_or_else(|| flames::pictures().into());
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = create_layers(device, [WIDTH as u32, HEIGHT as u32], PICTURES, format);
        for (z, whole) in (0..).zip(made.iter()) {
            let mut pixels = whole.clone();
            for mip_level in 0..texture.mip_level_count() {
                let size = texture.size().mip_level_size(mip_level, wgpu::TextureDimension::D2);
                let size = wgpu::Extent3d { depth_or_array_layers: 1, ..size };
                let origin = wgpu::Origin3d { x: 0, y: 0, z };
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo { mip_level, origin, ..texture.as_image_copy() },
                    &pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(size.width.saturating_mul(4)),
                        rows_per_image: None,
                    },
                    size,
                );
                pixels = flames::half(&pixels, [size.width, size.height].map(|it| it as usize));
            }
        }
        let bindings = bind(device, &self.layout, &texture);
        self.flames = Some(Image { bindings, layers: Vec::new() });
    }

    pub(crate) fn of(&self, effect: &Effect) -> Option<&Image> {
        if effect.made_of == Matter::Flames {
            return self.flames.as_ref();
        }
        self.loaded.get(&key_of(effect)?)
    }

    pub(crate) fn bindings_of<'a>(&'a self, image: Option<&'a Image>) -> &'a wgpu::BindGroup {
        image.map_or(&self.none, |it| &it.bindings)
    }
}

impl Image {
    /// The two layers seen when `part` of a life has passed, and how much of the second.
    pub(crate) fn cells_at(&self, part: f32) -> [f32; 3] {
        let last = self.layers.len().saturating_sub(1);
        let step = part.clamp(0.0, 1.0) * last as f32;
        let layer = |at: usize| self.layers.get(at.min(last)).map_or(0.0, |it| *it as f32);
        let first = step as usize;
        [layer(first), layer(first.saturating_add(1)), step.fract()]
    }
}

fn key_of(effect: &Effect) -> Option<(String, String)> {
    let EffectImage { sheet, animation } = effect.image.as_ref()?;
    Some((sheet.clone(), animation.clone()))
}

/// Places for some images of the same size with their smaller copies.
pub(crate) fn create_layers(
    device: &wgpu::Device,
    [width, height]: [u32; 2],
    count: usize,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    let depth_or_array_layers = u32::try_from(count).unwrap_or(u32::MAX);
    let size = wgpu::Extent3d { width, height, depth_or_array_layers };
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cells"),
        size,
        mip_level_count: size.max_mips(wgpu::TextureDimension::D2),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    texture: &wgpu::Texture,
) -> wgpu::BindGroup {
    let (view, sampler) = (view_of_layers(texture), create_sampler(device));
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("images"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
        ],
    })
}

/// All the layers of a texture, even if it has only one.
pub(crate) fn view_of_layers(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// Reads between pixels and between smaller copies.
pub(crate) fn create_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    })
}

/// Puts a texture and its smaller copies in a layer of another.
pub(crate) fn copy_layer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    (from, to): (&wgpu::Texture, &wgpu::Texture),
    layer: u32,
) {
    let mut encoder = device.create_command_encoder(&Default::default());
    for mip_level in 0..from.mip_level_count() {
        let origin = wgpu::Origin3d { x: 0, y: 0, z: layer };
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo { mip_level, ..from.as_image_copy() },
            wgpu::TexelCopyTextureInfo { mip_level, origin, ..to.as_image_copy() },
            from.size().mip_level_size(mip_level, wgpu::TextureDimension::D2),
        );
    }
    queue.submit([encoder.finish()]);
}

/// The pixels of one cell; clear ones beyond the image.
pub(crate) fn cut([width, height]: [u32; 2], image: &Texture, cell: u32) -> Texture {
    let columns = image.width.checked_div(width).unwrap_or_default().max(1);
    let [column, row] = [cell.checked_rem(columns), cell.checked_div(columns)];
    let left = column.unwrap_or_default().saturating_mul(width);
    let top = row.unwrap_or_default().saturating_mul(height);
    let wide = |pixels: u32| (pixels as usize).saturating_mul(BYTES_PER_PIXEL);
    let row = |y: u32| {
        let start = (top.saturating_add(y) as usize)
            .saturating_mul(wide(image.width))
            .saturating_add(wide(left));
        let row = image.rgba.get(start..start.saturating_add(wide(width)));
        row.map_or_else(|| vec![0; wide(width)], <[u8]>::to_vec)
    };
    Texture { width, height, rgba: (0..height).flat_map(row).collect() }
}
