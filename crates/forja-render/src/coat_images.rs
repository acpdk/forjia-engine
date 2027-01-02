use std::collections::BTreeMap;

use forja_assets::Content;

use crate::coats::STAGES;
use crate::material::{Materials, create_sampler};
use crate::mipmaps::Kind;
use crate::{ImageArt, MaterialArt};

/// What a shader calls the samplers of [`CoatImages`].
const SAMPLERS: [&str; 2] = ["soft", "pixelated"];
/// The same for its textures, and what the number of an image of each one is there.
const TEXTURES: [(&str, &str); 2] =
    [("images_of_colors", "ImageOfColors"), ("images_of_numbers", "ImageOfNumbers")];

/// The images of a material of the game, in the graphics card.
#[derive(Clone)]
pub(crate) struct CoatImages {
    /// How they are read: smoothed, and with their exact pixels.
    samplers: [wgpu::Sampler; SAMPLERS.len()],
    /// Those of colours in one texture, one behind the other, and those of numbers in another. With
    /// these two, a model reads the 16 textures that every graphics card allows. Numbers kept as
    /// colours would lose too much, because the steps of colours are coarser near 1.
    images: [wgpu::TextureView; TEXTURES.len()],
}

impl CoatImages {
    pub(crate) fn load(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        materials: &Materials,
        art: &MaterialArt,
    ) -> Self {
        Self {
            samplers: [false, true].map(|is_pixelated| create_sampler(device, None, is_pixelated)),
            images: [true, false].map(|is_color| {
                let joined = load_those(device, queue, materials, &art.images, is_color);
                let joined = joined.unwrap_or_else(|| materials.white(device, queue));
                joined.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2Array),
                    ..Default::default()
                })
            }),
        }
    }

    /// The samplers and the images, from the binding `first` on.
    pub(crate) fn layout(first: u32) -> impl Iterator<Item = wgpu::BindGroupLayoutEntry> {
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let images = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        };
        let kinds = [sampler; SAMPLERS.len()].into_iter().chain([images; TEXTURES.len()]);
        (first..).zip(kinds).map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: STAGES,
            ty,
            count: None,
        })
    }

    /// In the order of [`Self::layout`].
    pub(crate) fn resources(&self) -> impl Iterator<Item = wgpu::BindingResource<'_>> {
        let samplers = self.samplers.iter().map(wgpu::BindingResource::Sampler);
        samplers.chain(self.images.iter().map(wgpu::BindingResource::TextureView))
    }

    /// The same for the shader, where the name of each of `images` says its place.
    pub(crate) fn declare<'a>(
        (group, first): (u32, u32),
        images: impl Iterator<Item = (&'a String, &'a ImageArt)>,
    ) -> String {
        let samplers = SAMPLERS.into_iter().map(|name| (name, "sampler"));
        let textures = TEXTURES.into_iter().map(|(name, _)| (name, "texture_2d_array<f32>"));
        let all = samplers.chain(textures);
        let bindings = (first..).zip(all).map(|(binding, (name, kind))| {
            format!("@group({group}) @binding({binding}) var {name}: {kind};\n")
        });
        let (mut colors, mut others) = (0..u32::MAX, 0..u32::MAX);
        let numbers = images.filter_map(|(name, image)| {
            let [(_, of_colors), (_, of_numbers)] = TEXTURES;
            let (kind, layers) =
                if image.is_color { (of_colors, &mut colors) } else { (of_numbers, &mut others) };
            Some(format!("const {name} = {kind}({});\n", layers.next()?))
        });
        bindings.chain(numbers).collect()
    }
}

/// Those of `images` that are colours, or those that are not. `None` when there are none.
fn load_those(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    materials: &Materials,
    images: &BTreeMap<String, ImageArt>,
    is_color: bool,
) -> Option<wgpu::Texture> {
    let holds =
        if is_color { (Kind::Color, Content::Color) } else { (Kind::Data, Content::Numbers) };
    let those = images.values().filter(|it| it.is_color == is_color);
    let images = those.map(|it| {
        materials.upload_image((device, queue), &it.image, (holds.0, holds.1, None), true)
    });
    join(device, queue, &images.collect::<Vec<_>>())
}

/// Copies `images` into one texture, each in its layer. Those that are not like the first, which
/// `check` refuses, stay black.
fn join(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    images: &[wgpu::Texture],
) -> Option<wgpu::Texture> {
    let first = images.first()?;
    let joined = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("images of a material"),
        size: wgpu::Extent3d {
            depth_or_array_layers: u32::try_from(images.len()).ok()?,
            ..first.size()
        },
        mip_level_count: first.mip_level_count(),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: first.format(),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    let is_like_first =
        |it: &wgpu::Texture| it.size() == first.size() && it.format() == first.format();
    for (layer, image) in (0..).zip(images).filter(|(_, image)| is_like_first(image)) {
        for level in 0..first.mip_level_count() {
            let size = first.size().mip_level_size(level, wgpu::TextureDimension::D2);
            let mut to = wgpu::TexelCopyTextureInfo { mip_level: level, ..joined.as_image_copy() };
            to.origin.z = layer;
            let from = wgpu::TexelCopyTextureInfo { mip_level: level, ..image.as_image_copy() };
            encoder.copy_texture_to_texture(from, to, size.physical_size(first.format()));
        }
    }
    queue.submit([encoder.finish()]);
    Some(joined)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::cast_possible_truncation)]
mod tests {
    use forja_assets::Texture;

    use super::*;
    use crate::sprite_sheets::byte_of;
    use crate::squeeze::tests::{read, with_each, worst};

    /// The driver of most tests draws them whole, so this one asks for them compressed.
    #[test]
    fn squeezed_images_of_a_material_change_by_one_at_most() {
        with_each(|device, queue| {
            // Each block has one colour, and all of them have every number from 0 to 255.
            let pixel = |x: u32, y: u32| {
                let block = x / 4 + y / 4 * 128;
                [block % 256, (block * 7 + 3) % 256, 255 - block % 256, 255].map(|it| it as u8)
            };
            let rgba = (0..64).flat_map(|y| (0..512).flat_map(move |x| pixel(x, y))).collect();
            let image = Texture { width: 512, height: 64, rgba };
            let whole = image.rgba.as_chunks::<4>().0.iter().map(|it| it.map(f32::from));
            let whole: Vec<_> = whole.collect();
            let other = Texture { rgba: vec![9; image.rgba.len()], ..image };
            let images = [("a", other, false), ("b", image.clone(), true), ("c", image, false)];
            let images = images
                .map(|(name, image, is_color)| (name.to_string(), ImageArt { image, is_color }));
            let images = images.into();
            let materials = Materials::new(device);
            // As the file says them, also those of colours.
            for (is_color, layer) in [(true, 0), (false, 1)] {
                let joined = load_those(device, queue, &materials, &images, is_color).unwrap();
                assert!(joined.format().is_compressed());
                let mut numbers = read(device, queue, &joined, (0, layer));
                if is_color {
                    let colors = numbers.iter_mut().flat_map(|it| it.iter_mut().take(3));
                    colors.for_each(|it| *it = f32::from(byte_of(*it / 255.0)));
                }
                let worst = worst(&whole, &numbers);
                assert!(worst < 1.01, "{:?}: {worst}", joined.format());
            }
        });
    }
}
