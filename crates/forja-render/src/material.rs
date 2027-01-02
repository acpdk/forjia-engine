use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use forja_assets::{Alpha, Content, Material, Model, Texture, TextureUse, Wrap};
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::mipmaps::{Kind, Mipmaps};
use crate::squeeze::Squeezer;

const TEXTURES_PER_MATERIAL: usize = 5;
/// Sharpness of a floor seen from the side: samples along the direction it is squeezed in.
const ANISOTROPY: u16 = 8;

/// Turns the materials of a model into what the shader reads.
pub(crate) struct Materials {
    layout: wgpu::BindGroupLayout,
    mipmaps: Mipmaps,
    /// It waits for the first texture, so that a game without any opens sooner.
    squeezer: OnceCell<Squeezer>,
}

/// The opacity below which a texture has holes, in bits.
type Cutoff = Option<u32>;
/// The textures of one model already in the graphics card, by place and by what they are.
type Uploaded = BTreeMap<(usize, Content, Cutoff), wgpu::TextureView>;
/// Those of every model being loaded, by where their pixels are, what they are and whether they may
/// lose a little of their colours. Models that share a texture have it once.
pub(crate) type SharedViews = BTreeMap<(usize, Content, Cutoff, bool), wgpu::TextureView>;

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
        Self {
            layout: device.create_bind_group_layout(&descriptor),
            mipmaps: Mipmaps::new(device),
            squeezer: OnceCell::new(),
        }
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
        shared: &mut SharedViews,
    ) -> Vec<wgpu::BindGroup> {
        let white = self.white(device, queue).create_view(&Default::default());
        let textures = || model.meshes.iter().flat_map(|mesh| images_of(&mesh.material));
        // Pixel art keeps its exact colours.
        let pixelated = textures().filter_map(|(texture, ..)| texture.filter(|it| it.is_pixelated));
        let pixelated: BTreeSet<_> = pixelated.map(|it| it.index).collect();
        let mut uploaded = Uploaded::new();
        for (texture, content, cutoff) in textures() {
            let Some(index) = texture.map(|it| it.index) else { continue };
            if let Some(image) = model.textures.get(index) {
                let may_lose = !pixelated.contains(&index);
                let place = Arc::as_ptr(image).addr();
                let holes = cutoff.map(f32::to_bits);
                let view = shared.entry((place, content, holes, may_lose)).or_insert_with(|| {
                    let kind = if content == Content::Color { Kind::Color } else { Kind::Data };
                    let gpu = (device, queue);
                    let texture = self.upload_image(gpu, image, (kind, content, cutoff), may_lose);
                    texture.create_view(&Default::default())
                });
                uploaded.insert((index, content, holes), view.clone());
            }
        }
        let materials = model.meshes.iter().map(|mesh| &mesh.material);
        materials.map(|material| self.bind(device, material, &uploaded, &white)).collect()
    }

    /// Uploads one image, which takes less memory when it `may_lose` a little of its colours. With a
    /// cutoff, it has holes where its opacity is less, and is not lost in them from far.
    pub(crate) fn upload_image(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        image: &Texture,
        (kind, content, cutoff): (Kind, Content, Option<f32>),
        may_lose: bool,
    ) -> wgpu::Texture {
        let whole = self.mipmaps.upload(device, queue, image, (kind, cutoff));
        let squeezer = || self.squeezer.get_or_init(|| Squeezer::new(device));
        let squeezed =
            may_lose.then(|| squeezer().squeeze(device, queue, &whole, content)).flatten();
        squeezed.unwrap_or(whole)
    }

    /// The image of what has none.
    pub(crate) fn white(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
        let white = Texture { width: 1, height: 1, rgba: vec![u8::MAX; 4] };
        self.mipmaps.upload(device, queue, &white, (Kind::Data, None))
    }

    /// How a mesh without a material looks.
    pub(crate) fn plain(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::BindGroup {
        let white = self.white(device, queue).create_view(&Default::default());
        self.bind(device, &Material::default(), &Uploaded::new(), &white)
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
        let bound = images_of(material).map(|(texture, content, cutoff)| {
            let view =
                texture.and_then(|it| uploaded.get(&(it.index, content, cutoff.map(f32::to_bits))));
            (
                view.unwrap_or(white),
                create_sampler(device, texture, texture.is_some_and(|it| it.is_pixelated)),
            )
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

/// The textures of a material, what is in each, and the opacity below which the first has holes.
fn images_of(material: &Material) -> [(Option<TextureUse>, Content, Option<f32>); 5] {
    let [.., opacity] = material.base_color;
    let mut cutoff = match material.alpha {
        Alpha::Mask(cutoff) if opacity > 0.0 => Some(cutoff / opacity),
        _ => None,
    };
    material.textures().map(|(texture, content)| (texture, content, cutoff.take()))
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

pub(crate) fn create_sampler(
    device: &wgpu::Device,
    texture: Option<TextureUse>,
    is_pixelated: bool,
) -> wgpu::Sampler {
    let mode = |wrap| match wrap {
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
        Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
    };
    let [u, v] = texture.map_or([Wrap::Repeat; 2], |it| [it.wrap_u, it.wrap_v]);
    device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: mode(u),
        address_mode_v: mode(v),
        mag_filter: if is_pixelated { wgpu::FilterMode::Nearest } else { wgpu::FilterMode::Linear },
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: if is_pixelated { 1 } else { ANISOTROPY },
        ..Default::default()
    })
}
