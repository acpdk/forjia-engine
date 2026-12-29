use std::cell::OnceCell;
use std::collections::BTreeMap;

use forja_assets::Texture;
use forja_schema::{Animation, Sheet};
use wgpu::util::DeviceExt;

use crate::SheetArt;
use crate::images::{copy_layer, create_layers, create_sampler, cut, view_of_layers};
use crate::mipmaps::{Kind, Mipmaps};

/// The bindings of the sheets, of those in pixels and of the smooth ones.
pub(crate) struct SheetLayouts {
    pub(crate) pixels: wgpu::BindGroupLayout,
    pub(crate) smooth: wgpu::BindGroupLayout,
}

/// A sheet in the graphics card.
pub(crate) struct LoadedSheet {
    pub(crate) sheet: Sheet,
    pub(crate) bindings: wgpu::BindGroup,
    /// The first cell and the first layer of each block of cells of a smooth sheet.
    blocks: BTreeMap<(u32, bool), u32>,
    /// The cell that each layer has before those of the blocks, in order.
    layers: Vec<u32>,
}

impl LoadedSheet {
    /// The number by which the shaders know a cell of an animation of the sheet.
    pub(crate) fn number_of(&self, animation: &Animation, cell: u32) -> u32 {
        if !self.sheet.smooth {
            return cell;
        }
        if let Some(borders) = &animation.borders {
            return self.blocks.get(&(cell, borders.inner_corners)).copied().unwrap_or_default();
        }
        let layer = self.layers.binary_search(&cell).unwrap_or_default();
        u32::try_from(layer).unwrap_or_default()
    }
}

impl SheetLayouts {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let image = |filterable, view_dimension| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension,
            multisampled: false,
        };
        let flat = image(false, wgpu::TextureViewDimension::D2);
        let layers = image(true, wgpu::TextureViewDimension::D2Array);
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        Self {
            pixels: create_layout(device, "sheet", &[numbers, flat, flat]),
            smooth: create_layout(device, "smooth sheet", &[numbers, layers, layers, sampler]),
        }
    }

    /// `mipmaps` is only made when a sheet is smooth.
    pub(crate) fn load(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        art: &SheetArt,
        mipmaps: &OnceCell<Mipmaps>,
    ) -> LoadedSheet {
        let SheetArt { sheet, image, relief } = art;
        let [width, height] = sheet.cell;
        let columns = image.width.checked_div(width).unwrap_or_default().max(1);
        let numbers = [width, height, columns, u32::from(relief.is_some())];
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sheet"),
            contents: &numbers.map(u32::to_le_bytes).concat(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let numbers = numbers.as_entire_binding();
        let data = wgpu::TextureFormat::Rgba8Unorm;
        if !sheet.smooth {
            let load = |format, texture: &Texture| {
                let size = (texture.width, texture.height);
                upload(device, queue, format, size, &texture.rgba)
            };
            let color = load(wgpu::TextureFormat::Rgba8UnormSrgb, image);
            let relief = match relief {
                Some(relief) => load(data, relief),
                None => upload(device, queue, data, (1, 1), &[0; 4]),
            };
            let resources = [
                numbers,
                wgpu::BindingResource::TextureView(&color),
                wgpu::BindingResource::TextureView(&relief),
            ];
            let bindings = bind(device, &self.pixels, resources);
            return LoadedSheet {
                sheet: sheet.clone(),
                bindings,
                blocks: BTreeMap::new(),
                layers: Vec::new(),
            };
        }
        let (mipmaps, cells) = (mipmaps.get_or_init(|| Mipmaps::new(device)), sheet.used_cells());
        let mut blocks = BTreeMap::new();
        let mut in_layers = cells.clone();
        for block in sheet.used_blocks() {
            blocks.insert(block, u32::try_from(in_layers.len()).unwrap_or(u32::MAX));
            in_layers.extend(cells_of_block(block, columns));
        }
        let load = |kind, format, image: &Texture| {
            let layers = create_layers(device, sheet.cell, in_layers.len().max(1), format);
            for (layer, cell) in (0..).zip(&in_layers) {
                let mut cell = cut(sheet.cell, image, *cell);
                if kind == Kind::Mixed {
                    multiply_by_opacity(&mut cell);
                }
                let whole = mipmaps.upload(device, queue, &cell, kind);
                copy_layer(device, queue, (&whole, &layers), layer);
            }
            view_of_layers(&layers)
        };
        let color = load(Kind::Mixed, wgpu::TextureFormat::Rgba8UnormSrgb, image);
        let relief = match relief {
            Some(relief) => load(Kind::Data, data, relief),
            None => view_of_layers(&create_layers(device, [1, 1], 1, data)),
        };
        let sampler = create_sampler(device);
        let resources = [
            numbers,
            wgpu::BindingResource::TextureView(&color),
            wgpu::BindingResource::TextureView(&relief),
            wgpu::BindingResource::Sampler(&sampler),
        ];
        let bindings = bind(device, &self.smooth, resources);
        LoadedSheet { sheet: sheet.clone(), bindings, blocks, layers: cells }
    }
}

/// The 9 cells of a block, by rows, and the one with its inner corners if it has them, as
/// `sprite_place.wgsl` counts them.
fn cells_of_block((first, has_inner_corners): (u32, bool), columns: u32) -> Vec<u32> {
    let rows = (0..3_u32).map(|row| first.saturating_add(row.saturating_mul(columns)));
    let block = rows.flat_map(|row| (0..3).map(move |column| row.saturating_add(column)));
    block.chain(has_inner_corners.then(|| first.saturating_add(3))).collect()
}

/// Multiplies the light of each pixel by how opaque it is.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn multiply_by_opacity(image: &mut Texture) {
    let to_light = |byte: u8| {
        let part = f32::from(byte) / 255.0;
        if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
    };
    let to_byte = |light: f32| {
        let part = if light <= 0.003_130_8 {
            light * 12.92
        } else {
            1.055 * light.powf(1.0 / 2.4) - 0.055
        };
        (part * 255.0).round() as u8
    };
    let lights: Vec<f32> = (0..=u8::MAX).map(to_light).collect();
    let (pixels, _) = image.rgba.as_chunks_mut::<4>();
    for [red, green, blue, opacity] in pixels {
        match *opacity {
            u8::MAX => {}
            0 => [*red, *green, *blue] = [0; 3],
            _ => {
                let share = f32::from(*opacity) / 255.0;
                for color in [red, green, blue] {
                    let light = lights.get(usize::from(*color)).copied().unwrap_or_default();
                    *color = to_byte(light * share);
                }
            }
        }
    }
}

pub(crate) fn create_layout(
    device: &wgpu::Device,
    label: &str,
    types: &[wgpu::BindingType],
) -> wgpu::BindGroupLayout {
    let entries = (0..).zip(types).map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
        binding,
        // The function for each corner asks how many tiles there are.
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: *ty,
        count: None,
    });
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries: &entries.collect::<Vec<_>>(),
    })
}

fn bind<const COUNT: usize>(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: [wgpu::BindingResource<'_>; COUNT],
) -> wgpu::BindGroup {
    let entries = (0..).zip(resources);
    let entries = entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sheet"),
        layout,
        entries: &entries.collect::<Vec<_>>(),
    })
}

/// Puts an image in the graphics card without smaller copies, which would mix its pixels.
pub(crate) fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
    bytes: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sheet"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let bytes_per_row = u32::try_from(bytes.len()).ok().and_then(|it| it.checked_div(height));
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), bytes, layout, size);
    texture.create_view(&Default::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_count_by_their_opacity_and_clear_ones_not_at_all() {
        let rgba = [[200, 100, 0, 255], [255, 255, 255, 0], [255, 0, 255, 128], [9, 9, 9, 1]];
        let mut image = Texture { width: 4, height: 1, rgba: rgba.concat() };
        multiply_by_opacity(&mut image);
        // Half of the light is 188 of 255 in sRGB.
        let expected = [[200, 100, 0, 255], [0; 4], [188, 0, 188, 128], [0, 0, 0, 1]];
        assert_eq!(image.rgba, expected.concat());
    }
}
