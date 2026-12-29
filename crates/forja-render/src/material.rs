use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use forja_assets::{Alpha, Content, Material, Model, Texture, TextureUse, Wrap};
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::mipmaps::Mipmaps;
use crate::squeeze::Squeezer;
use crate::tiles::Tiles;

const TEXTURES_PER_MATERIAL: usize = 5;
/// Sharpness of a floor seen from the side: samples along the direction it is squeezed in.
const ANISOTROPY: u16 = 8;

/// Turns the materials of a model into what the shader reads.
pub(crate) struct Materials {
    layout: wgpu::BindGroupLayout,
    mipmaps: Mipmaps,
    /// It waits for the first texture, so that a game without any opens sooner.
    squeezer: OnceCell<Option<Squeezer>>,
    noises: OnceCell<wgpu::TextureView>,
    /// Takes its place in surfaces that need none.
    no_noises: wgpu::TextureView,
    noise_sampler: wgpu::Sampler,
    /// They wait for the first program too, and these take their place.
    tiles: OnceCell<Tiles>,
    no_tiles: (wgpu::TextureView, wgpu::Buffer),
}

/// The textures of one model already in the graphics card, by place and by what they are.
type Uploaded = BTreeMap<(usize, Content), wgpu::TextureView>;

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
        let mut entries: Vec<_> =
            (0..).zip([numbers].into_iter().chain(kinds)).map(|(at, ty)| entry(at, ty)).collect();
        let noise = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        };
        let table = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let of_programs = [noise, sampler, image, image, sampler, table];
        entries.extend((11..).zip(of_programs).map(|(at, ty)| entry(at, ty)));
        let descriptor =
            wgpu::BindGroupLayoutDescriptor { label: Some("material"), entries: &entries };
        Self {
            layout: device.create_bind_group_layout(&descriptor),
            mipmaps: Mipmaps::new(device),
            squeezer: OnceCell::new(),
            noises: OnceCell::new(),
            tiles: OnceCell::new(),
            no_tiles: no_tiles(device),
            no_noises: noise_texture(device, 1).create_view(&Default::default()),
            noise_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                address_mode_w: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    /// The noise that programs use, which waits for the first of them.
    fn noises(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> &wgpu::TextureView {
        self.noises.get_or_init(|| {
            let side = forja_made::NOISE_SIDE;
            let texture = noise_texture(device, side);
            let numbers = forja_made::noises().into_iter().flatten();
            let bytes: Vec<u8> =
                numbers.flat_map(|it| half::f16::from_f32(it).to_le_bytes()).collect();
            let row = side.saturating_mul(8);
            let layout = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(side),
            };
            queue.write_texture(texture.as_image_copy(), &bytes, layout, texture.size());
            texture.create_view(&Default::default())
        })
    }

    /// Where what the programs say is kept.
    pub(crate) fn tiles(&self, device: &wgpu::Device) -> &Tiles {
        self.tiles.get_or_init(|| Tiles::new(device, &self.layout))
    }

    pub(crate) fn tiles_there_are(&self) -> Option<&Tiles> {
        self.tiles.get()
    }

    pub(crate) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// Uploads every material of `model`, in the order of its meshes, each with the number that its
    /// tiles have, or 0.
    pub(crate) fn upload(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        model: &Model,
    ) -> Vec<(wgpu::BindGroup, u32)> {
        let white = Texture { width: 1, height: 1, rgba: vec![u8::MAX; 4] };
        let white = self.mipmaps.upload(device, queue, &white, false);
        let white = white.create_view(&Default::default());
        let textures = || model.meshes.iter().flat_map(|mesh| mesh.material.textures());
        // Pixel art keeps its exact colours.
        let pixelated = textures().filter_map(|(texture, _)| texture.filter(|it| it.is_pixelated));
        let pixelated: BTreeSet<_> = pixelated.map(|it| it.index).collect();
        let mut uploaded = Uploaded::new();
        for (texture, content) in textures() {
            let Some(index) = texture.map(|it| it.index) else { continue };
            if let Some(image) = model.textures.get(index) {
                uploaded.entry((index, content)).or_insert_with(|| {
                    let is_color = content == Content::Color;
                    let whole = self.mipmaps.upload(device, queue, image, is_color);
                    let squeezer = self
                        .squeezer
                        .get_or_init(|| Squeezer::new(device))
                        .as_ref()
                        .filter(|_| !pixelated.contains(&index));
                    let squeezed =
                        squeezer.and_then(|it| it.squeeze(device, queue, &whole, content));
                    squeezed.unwrap_or(whole).create_view(&Default::default())
                });
            }
        }
        let materials = model.meshes.iter().map(|mesh| &mesh.material);
        let named = materials.map(|material| {
            let name = material.made.as_ref().map_or(0, |_| self.tiles(device).name());
            (self.bind((device, queue), (material, name), &uploaded, &white), name)
        });
        named.collect()
    }

    /// How a mesh without a material looks.
    pub(crate) fn plain(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::BindGroup {
        let white = Texture { width: 1, height: 1, rgba: vec![u8::MAX; 4] };
        let white = self.mipmaps.upload(device, queue, &white, false);
        let white = white.create_view(&Default::default());
        self.bind((device, queue), (&Material::default(), 0), &Uploaded::new(), &white)
    }

    fn bind(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        (material, name): (&Material, u32),
        uploaded: &Uploaded,
        white: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("material"),
            contents: &numbers_of(material, name),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bound = material.textures().map(|(texture, content)| {
            let view = texture.and_then(|it| uploaded.get(&(it.index, content)));
            (view.unwrap_or(white), create_sampler(device, texture))
        });
        let images = bound.iter().flat_map(|(view, sampler)| {
            [wgpu::BindingResource::TextureView(view), wgpu::BindingResource::Sampler(sampler)]
        });
        let noises = match material.made {
            Some(_) => self.noises(device, queue),
            None => &self.no_noises,
        };
        let (none, no_table) = &self.no_tiles;
        let tiles = material.made.as_ref().map(|_| self.tiles(device));
        let views = tiles.map_or([none; 2], |it| [&it.color_view, &it.look_view]);
        let noises = [
            wgpu::BindingResource::TextureView(noises),
            wgpu::BindingResource::Sampler(&self.noise_sampler),
            wgpu::BindingResource::TextureView(views[0]),
            wgpu::BindingResource::TextureView(views[1]),
            wgpu::BindingResource::Sampler(tiles.map_or(&self.noise_sampler, |it| &it.sampler)),
            tiles.map_or(no_table, |it| &it.table).as_entire_binding(),
        ];
        let resources = [numbers.as_entire_binding()].into_iter().chain(images).chain(noises);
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

fn no_tiles(device: &wgpu::Device) -> (wgpu::TextureView, wgpu::Buffer) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("no tiles"),
        texture_binding_view_dimension: None,
        size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let table = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("no tiles"),
        size: 16,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    (texture.create_view(&Default::default()), table)
}

fn noise_texture(device: &wgpu::Device, side: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("noise"),
        texture_binding_view_dimension: None,
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: side },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// The numbers of the shader's `Material`.
fn numbers_of(material: &Material, name: u32) -> Vec<u8> {
    let (cutoff, is_see_through) = match material.alpha {
        Alpha::Opaque => (0.0, false),
        Alpha::Mask(cutoff) => (cutoff, false),
        Alpha::Blend => (0.0, true),
    };
    let relief = material.normal_texture.map_or(0.0, |_| material.normal_scale);
    let [r, g, b] = material.emissive;
    let as_number = |is_true| f32::from(u8::from(is_true));
    let surface = [material.metallic, material.roughness, relief, material.occlusion_strength];
    let rules = [cutoff, as_number(is_see_through), as_number(material.unlit), name as f32];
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
