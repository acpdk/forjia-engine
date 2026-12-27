use std::collections::BTreeMap;

use forja_assets::{Alpha, Material, Model, Texture, TextureUse, Wrap};
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::mipmaps::Mipmaps;

const TEXTURES_PER_MATERIAL: usize = 5;
/// Sharpness of a floor seen from the side: samples along the direction it is squeezed in.
const ANISOTROPY: u16 = 8;

/// Turns the materials of a model into what the shader reads.
pub(crate) struct Materials {
    layout: wgpu::BindGroupLayout,
    mipmaps: Mipmaps,
}

/// The textures of one model already in the graphics card, by place and by whether they are colours.
type Uploaded = BTreeMap<(usize, bool), wgpu::TextureView>;

impl Materials {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        };
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let image = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let kinds = [image, sampler].into_iter().cycle().take(TEXTURES_PER_MATERIAL * 2);
        let entries: Vec<_> =
            (0..).zip([numbers].into_iter().chain(kinds)).map(|(at, ty)| entry(at, ty)).collect();
        let descriptor =
            wgpu::BindGroupLayoutDescriptor { label: Some("material"), entries: &entries };
        Self { layout: device.create_bind_group_layout(&descriptor), mipmaps: Mipmaps::new(device) }
    }

    pub(crate) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Uploads every material of `model`, in the order of its meshes.
    pub(crate) fn upload(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &Model,
    ) -> Vec<wgpu::BindGroup> {
        let white = Texture { width: 1, height: 1, rgba: vec![u8::MAX; 4] };
        let white = self.mipmaps.upload(device, queue, &white, false);
        let mut uploaded = Uploaded::new();
        for (texture, is_color) in model.meshes.iter().flat_map(|mesh| textures(&mesh.material)) {
            let Some(index) = texture.map(|it| it.index) else { continue };
            if let Some(image) = model.textures.get(index) {
                uploaded
                    .entry((index, is_color))
                    .or_insert_with(|| self.mipmaps.upload(device, queue, image, is_color));
            }
        }
        let materials = model.meshes.iter().map(|mesh| &mesh.material);
        materials.map(|material| self.bind(device, material, &uploaded, &white)).collect()
    }

    fn bind(
        &self,
        device: &wgpu::Device,
        material: &Material,
        uploaded: &Uploaded,
        white: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("material"),
            contents: &numbers_of(material),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bound = textures(material).map(|(texture, is_color)| {
            let view = texture.and_then(|it| uploaded.get(&(it.index, is_color)));
            (view.unwrap_or(white), create_sampler(device, texture))
        });
        let images = bound.iter().flat_map(|(view, sampler)| {
            [wgpu::BindingResource::TextureView(view), wgpu::BindingResource::Sampler(sampler)]
        });
        let resources = [numbers.as_entire_binding()].into_iter().chain(images);
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("material"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}

/// The textures in the order of the shader, and whether each one is a colour.
fn textures(material: &Material) -> [(Option<TextureUse>, bool); TEXTURES_PER_MATERIAL] {
    [
        (material.base_texture, true),
        (material.metal_rough_texture, false),
        (material.normal_texture, false),
        (material.occlusion_texture, false),
        (material.emissive_texture, true),
    ]
}

/// The numbers of the shader's `Material`.
fn numbers_of(material: &Material) -> Vec<u8> {
    let (cutoff, is_see_through) = match material.alpha {
        Alpha::Opaque => (0.0, false),
        Alpha::Mask(cutoff) => (cutoff, false),
        Alpha::Blend => (0.0, true),
    };
    let relief = material.normal_texture.map_or(0.0, |_| material.normal_scale);
    let [r, g, b] = material.emissive;
    let as_number = |is_true| f32::from(u8::from(is_true));
    let surface = [material.metallic, material.roughness, relief, material.occlusion_strength];
    let rules = [cutoff, as_number(is_see_through), as_number(material.unlit), 0.0];
    to_bytes(&[material.base_color, [r, g, b, 0.0], surface, rules].concat())
}

fn create_sampler(device: &wgpu::Device, texture: Option<TextureUse>) -> wgpu::Sampler {
    let mode = |wrap| match wrap {
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
        Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
    };
    let is_pixelated = texture.is_some_and(|it| it.is_pixelated);
    device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: texture.map_or_else(Default::default, |it| mode(it.wrap_u)),
        address_mode_v: texture.map_or_else(Default::default, |it| mode(it.wrap_v)),
        mag_filter: if is_pixelated { wgpu::FilterMode::Nearest } else { wgpu::FilterMode::Linear },
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: if is_pixelated { 1 } else { ANISOTROPY },
        ..Default::default()
    })
}
