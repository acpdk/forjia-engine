use std::iter::once;

use forja_assets::{Content, Texture};

use crate::material::{Materials, create_sampler};
use crate::mipmaps::Kind;
use crate::sprite_sheets::byte_of;
use crate::{ImageArt, MaterialArt};

/// What a shader calls the samplers of [`CoatImages`].
const SAMPLERS: [&str; 2] = ["soft", "pixelated"];

/// The images of a material of the game, in the graphics card.
#[derive(Clone)]
pub(crate) struct CoatImages {
    /// How they are read: smoothed, and with their exact pixels.
    samplers: [wgpu::Sampler; SAMPLERS.len()],
    /// All of them in one texture, one behind the other: a surface already reads nearly all the
    /// textures that every graphics card allows.
    images: wgpu::TextureView,
}

impl CoatImages {
    pub(crate) fn load(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        materials: &Materials,
        art: &MaterialArt,
    ) -> Self {
        let images: Vec<_> = art
            .images
            .values()
            .map(|ImageArt { image, is_color }| {
                let gpu = (device, queue);
                if *is_color {
                    return materials.upload_image(gpu, image, (Kind::Color, Content::Color), true);
                }
                materials.upload_image(gpu, &as_color(image), (Kind::Mixed, Content::Color), true)
            })
            .collect();
        let joined = join(device, queue, &images).unwrap_or_else(|| materials.white(device, queue));
        Self {
            samplers: [false, true].map(|is_pixelated| create_sampler(device, None, is_pixelated)),
            images: joined.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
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
        let kinds = [sampler; SAMPLERS.len()].into_iter().chain(once(images));
        (first..).zip(kinds).map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        })
    }

    /// In the order of [`Self::layout`].
    pub(crate) fn resources(&self) -> impl Iterator<Item = wgpu::BindingResource<'_>> {
        let samplers = self.samplers.iter().map(wgpu::BindingResource::Sampler);
        samplers.chain(once(wgpu::BindingResource::TextureView(&self.images)))
    }

    /// The same for the shader, where each of `names` is the number of its image.
    pub(crate) fn declare<'a>(
        (group, first): (u32, u32),
        names: impl Iterator<Item = &'a String>,
    ) -> String {
        let samplers = SAMPLERS.into_iter().map(|name| (name, "sampler"));
        let all = samplers.chain(once(("images", "texture_2d_array<f32>")));
        let bindings = (first..).zip(all).map(|(binding, (name, kind))| {
            format!("@group({group}) @binding({binding}) var {name}: {kind};\n")
        });
        let numbers =
            (0..).zip(names).map(|(at, name): (u32, _)| format!("const {name} = {at};\n"));
        bindings.chain(numbers).collect()
    }
}

/// Plain numbers written so that the graphics card, which reads all as colours, gives them back.
fn as_color(image: &Texture) -> Texture {
    let colors: Vec<u8> = (0..=u8::MAX).map(|it| byte_of(f32::from(it) / 255.0)).collect();
    let mut rgba = image.rgba.clone();
    // The opacity of a colour is a plain number already.
    for number in rgba.as_chunks_mut::<4>().0.iter_mut().flat_map(|pixel| pixel.iter_mut().take(3))
    {
        *number = colors.get(usize::from(*number)).copied().unwrap_or(*number);
    }
    Texture { rgba, ..*image }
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
