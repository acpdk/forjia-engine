use gltf::material::AlphaMode;
use gltf::texture::{MagFilter, WrappingMode};

use crate::{Alpha, AssetError, Content, Material, TextureUse, Wrap};

/// The only UV map this engine reads.
const UV_MAP: u32 = 0;
/// Most relief, and most light a surface gives. The picture shows no more than 1.
const MAX_STRENGTH: f32 = 1_000.0;

impl Default for Material {
    /// A white and rough surface, for a mesh without a material. The specification makes it metal,
    /// which hardly anybody wants.
    fn default() -> Self {
        Self {
            base_color: [1.0; 4],
            base_texture: None,
            metallic: 0.0,
            roughness: 1.0,
            metal_rough_texture: None,
            normal_texture: None,
            normal_scale: 1.0,
            occlusion_texture: None,
            occlusion_strength: 1.0,
            emissive: [0.0; 3],
            emissive_texture: None,
            alpha: Alpha::Opaque,
            double_sided: false,
            unlit: false,
            made: None,
        }
    }
}

impl Material {
    /// Every texture it may use, and what is in it: base, metal and roughness, normals, occlusion
    /// and light of its own.
    pub fn textures(&self) -> [(Option<TextureUse>, Content); 5] {
        [
            (self.base_texture, Content::Color),
            (self.metal_rough_texture, Content::Numbers),
            (self.normal_texture, Content::Relief),
            (self.occlusion_texture, Content::Numbers),
            (self.emissive_texture, Content::Color),
        ]
    }
}

impl From<gltf::Texture<'_>> for TextureUse {
    fn from(texture: gltf::Texture<'_>) -> Self {
        let sampler = texture.sampler();
        Self {
            index: texture.source().index(),
            wrap_u: sampler.wrap_s().into(),
            wrap_v: sampler.wrap_t().into(),
            is_pixelated: sampler.mag_filter() == Some(MagFilter::Nearest),
        }
    }
}

impl From<WrappingMode> for Wrap {
    fn from(mode: WrappingMode) -> Self {
        match mode {
            WrappingMode::Repeat => Self::Repeat,
            WrappingMode::MirroredRepeat => Self::Mirror,
            WrappingMode::ClampToEdge => Self::Clamp,
        }
    }
}

/// Whether the shadows of small corners use the UV map this engine reads.
pub(crate) fn has_usable_occlusion(material: &gltf::Material<'_>) -> bool {
    material.occlusion_texture().is_some_and(|it| it.tex_coord() == UV_MAP)
}

pub(crate) fn read(material: &gltf::Material<'_>) -> Result<Material, AssetError> {
    if material.index().is_none() {
        return Ok(Material::default());
    }
    let surface = material.pbr_metallic_roughness();
    let normal = material.normal_texture();
    let occlusion = material.occlusion_texture().filter(|_| has_usable_occlusion(material));
    let strength = material.emissive_strength().unwrap_or(1.0).clamp(0.0, MAX_STRENGTH);
    let share = |number: f32| number.clamp(0.0, 1.0);
    Ok(Material {
        base_color: surface.base_color_factor().map(share),
        base_texture: texture(surface.base_color_texture())?,
        metallic: share(surface.metallic_factor()),
        roughness: share(surface.roughness_factor()),
        metal_rough_texture: texture(surface.metallic_roughness_texture())?,
        normal_scale: normal
            .as_ref()
            .map_or(1.0, |it| it.scale().clamp(-MAX_STRENGTH, MAX_STRENGTH)),
        normal_texture: normal.map(|it| on_uv_map(it.texture(), it.tex_coord())).transpose()?,
        occlusion_strength: occlusion.as_ref().map_or(1.0, |it| share(it.strength())),
        occlusion_texture: occlusion.map(|it| it.texture().into()),
        emissive: material.emissive_factor().map(|channel| share(channel) * strength),
        emissive_texture: texture(material.emissive_texture())?,
        alpha: match material.alpha_mode() {
            AlphaMode::Opaque => Alpha::Opaque,
            AlphaMode::Mask => Alpha::Mask(share(material.alpha_cutoff().unwrap_or(0.5))),
            AlphaMode::Blend => Alpha::Blend,
        },
        double_sided: material.double_sided(),
        unlit: material.unlit(),
        made: None,
    })
}

fn texture(info: Option<gltf::texture::Info<'_>>) -> Result<Option<TextureUse>, AssetError> {
    info.map(|it| on_uv_map(it.texture(), it.tex_coord())).transpose()
}

fn on_uv_map(texture: gltf::Texture<'_>, uv_map: u32) -> Result<TextureUse, AssetError> {
    if uv_map == UV_MAP {
        return Ok(texture.into());
    }
    Err(AssetError::new("a material uses a second UV map", "Use one UV map for all the textures."))
}
