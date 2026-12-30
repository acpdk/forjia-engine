use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use glam::Vec3;

use crate::AssetError;
use crate::geometry::Geometry;
use crate::source::Source;
use crate::{Rig, Shift};

/// Most triangles of one model.
pub const MAX_TRIANGLES: usize = 2_000_000;
/// Most corners of one model.
pub const MAX_VERTICES: usize = 2_000_000;
/// Largest width or height of a texture, in pixels.
pub const MAX_TEXTURE_SIDE: u32 = 8_192;

const KNOWN_EXTENSIONS: [&str; 2] = ["KHR_materials_emissive_strength", "KHR_materials_unlit"];
/// What a corner takes in the graphics card without bones and weights.
const BYTES_PER_STILL_VERTEX: usize = size_of::<Vertex>() - 16;
/// What a [`Shift`] takes in the graphics card.
const BYTES_PER_SHIFT: usize = 20;
const MAX_IGNORED: usize = 5;
const MAX_IGNORED_LENGTH: usize = 50;

/// A 3D model. Metres, Y up, right-handed.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// One mesh for each material in use.
    pub meshes: Vec<Mesh>,
    /// The images the materials use. Several models may hold the same one, see [`SharedTextures`].
    pub textures: Vec<Arc<Texture>>,
    /// Its bones, shapes and animations; nothing when it cannot move by itself.
    pub rig: Option<Rig>,
    /// Lowest and highest corner of the box around the model, at rest.
    pub bounds: [Vec3; 2],
    /// What the file has and this engine leaves out, such as lines or glTF extensions.
    pub ignored: Vec<String>,
}

/// Every triangle with the same material.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// Corners of the triangles.
    pub vertices: Vec<Vertex>,
    /// Three per triangle, counter-clockwise seen from outside; each is below `vertices.len()`.
    pub indices: Vec<u32>,
    /// How its surface looks.
    pub material: Material,
    /// How far each shape of the [`Rig`] takes each corner, in the order of `vertices`.
    pub shifts: Vec<Shift>,
}

/// A corner of a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Place in the model, or before its bones move it when the model has a [`Rig`].
    pub position: Vec3,
    /// Direction away from the surface, of length 1.
    pub normal: Vec3,
    /// Place in the textures; 0 to 1 is the whole image, from the top left.
    pub uv: [f32; 2],
    /// Multiplies the colour of the material, linear; 65535 leaves it as it is.
    pub color: [u16; 4],
    /// The bones it follows, by their order in [`Rig::pose`].
    pub bones: [u16; 4],
    /// How much it follows each one; together they make 65535.
    pub weights: [u16; 4],
}

/// How a surface looks, as glTF's metallic and roughness model defines it.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// Linear RGB and opacity.
    pub base_color: [f32; 4],
    /// Image that multiplies `base_color`, in sRGB.
    pub base_texture: Option<TextureUse>,
    /// 0 is plastic or wood, 1 is metal.
    pub metallic: f32,
    /// 0 is a mirror, 1 is chalk.
    pub roughness: f32,
    /// Image that multiplies `roughness` with its green and `metallic` with its blue.
    pub metal_rough_texture: Option<TextureUse>,
    /// Image with small relief.
    pub normal_texture: Option<TextureUse>,
    /// How strong the relief is.
    pub normal_scale: f32,
    /// Image whose red darkens the light that comes from everywhere.
    pub occlusion_texture: Option<TextureUse>,
    /// How strong that darkening is, from 0 to 1.
    pub occlusion_strength: f32,
    /// Light the surface gives, linear RGB.
    pub emissive: [f32; 3],
    /// Image that multiplies `emissive`, in sRGB.
    pub emissive_texture: Option<TextureUse>,
    /// What transparency means.
    pub alpha: Alpha,
    /// Whether the back of each triangle is drawn too.
    pub double_sided: bool,
    /// Whether to show the base colour as it is, without light.
    pub unlit: bool,
}

/// What the transparency of a surface means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alpha {
    /// It is ignored.
    Opaque,
    /// A point less opaque than this is not drawn.
    Mask(f32),
    /// What is behind shows through.
    Blend,
}

/// One image and how it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureUse {
    /// Place in [`Model::textures`].
    pub index: usize,
    /// What is beyond the left and right edges.
    pub wrap_u: Wrap,
    /// What is beyond the top and bottom edges.
    pub wrap_v: Wrap,
    /// Whether near pixels stay square, for pixel art.
    pub is_pixelated: bool,
}

/// What the pixels of a texture are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Content {
    /// sRGB colours, and how opaque they are.
    Color,
    /// A plain number in each channel, such as how rough it is.
    Numbers,
    /// Where a surface looks.
    Relief,
}

/// What a texture shows beyond its edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    /// It starts again.
    Repeat,
    /// It starts again, mirrored.
    Mirror,
    /// The last pixel goes on.
    Clamp,
}

/// An image, 4 bytes per pixel in rows from top to bottom: red, green, blue and opacity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    /// Width in pixels, from 1 to [`MAX_TEXTURE_SIDE`].
    pub width: u32,
    /// Height in pixels, from 1 to [`MAX_TEXTURE_SIDE`].
    pub height: u32,
    /// The pixels.
    pub rgba: Vec<u8>,
}

/// The textures of the models already counted by [`Model::graphics_bytes`], which must outlive it.
#[derive(Debug, Default)]
pub struct HeldTextures(BTreeSet<(usize, Content)>);

impl HeldTextures {
    /// How many there are. One that is both a colour and numbers is one.
    pub fn count(&self) -> usize {
        self.0.iter().map(|(place, _)| place).collect::<BTreeSet<_>>().len()
    }
}

/// The textures of several models, so that those with the same pixels are in memory once.
#[derive(Debug, Default)]
pub struct SharedTextures(Vec<Arc<Texture>>);

impl SharedTextures {
    /// Changes each texture of `model` for the equal one of an earlier model, if there is one.
    pub fn share(&mut self, model: &mut Model) {
        for texture in &mut model.textures {
            // Different images differ in their first pixels, so comparing them all is quick.
            match self.0.iter().find(|it| *it == texture) {
                Some(same) => *texture = Arc::clone(same),
                None => self.0.push(Arc::clone(texture)),
            }
        }
    }
}

impl Model {
    /// Reads `file`, a GLB with everything inside. Its path is relative to `folder`, uses `/`
    /// and does not leave it.
    ///
    /// # Errors
    /// When the file cannot be read or [`from_glb`](Self::from_glb) refuses it.
    pub fn load(folder: &Path, file: &str) -> Result<Self, AssetError> {
        Self::from_glb(&crate::source::read(folder, file)?)
    }

    /// Reads the bytes of a GLB file.
    ///
    /// # Errors
    /// When it is damaged, needs other files, is above a limit or needs a glTF extension this
    /// engine does not have.
    pub fn from_glb(bytes: &[u8]) -> Result<Self, AssetError> {
        let source = Source::new(bytes)?;
        let geometry = Geometry::read(&source)?;
        let textures = crate::texture::read_all(&source)?;
        let document = &source.document;
        let rig = geometry.rig;
        let has_animations = rig.as_ref().is_some_and(|rig| rig.animations().next().is_some());
        let ignored = [
            ("animations", document.animations().len() > 0 && !has_animations),
            ("bones after the first four of a corner", geometry.has_more_bones),
            (
                "occlusion on a second UV map",
                document.materials().any(|it| {
                    it.occlusion_texture().is_some() && !crate::material::has_usable_occlusion(&it)
                }),
            ),
            ("lines and points", geometry.has_lines),
        ];
        Ok(Self {
            meshes: geometry.meshes,
            textures: textures.into_iter().map(Arc::new).collect(),
            rig,
            bounds: geometry.bounds,
            ignored: ignored
                .iter()
                .filter(|(_, is_there)| *is_there)
                .map(|(name, _)| (*name).to_string())
                .chain(unknown_extensions(document))
                .collect(),
        })
    }

    /// Memory it takes in a graphics card that cannot compress its textures. One used both as a
    /// colour and as numbers is there twice, and its smaller copies add a third. One that is not used counts as if it were.
    /// What `held` already has takes nothing more, and what this model takes is left in it.
    pub fn graphics_bytes(&self, held: &mut HeldTextures) -> usize {
        let vertex = if self.rig.is_some() { size_of::<Vertex>() } else { BYTES_PER_STILL_VERTEX };
        let meshes = self.meshes.iter().map(|mesh| {
            let vertices = mesh.vertices.len().saturating_mul(vertex);
            let shifts = mesh.shifts.len().saturating_mul(BYTES_PER_SHIFT);
            let vertices = vertices.saturating_add(shifts);
            // Its copies with fewer triangles take as much as the whole one, together.
            vertices.saturating_add(size_of_val(&mesh.indices[..]).saturating_mul(2))
        });
        let uses = self.meshes.iter().flat_map(|mesh| mesh.material.textures());
        let uses = uses.filter_map(|(texture, content)| Some((texture?.index, content)));
        let mut uses: BTreeSet<_> = uses.collect();
        for index in 0..self.textures.len() {
            if !uses.iter().any(|(used, _)| *used == index) {
                uses.insert((index, Content::Numbers));
            }
        }
        let textures = uses.iter().filter_map(|(index, content)| {
            let texture = self.textures.get(*index)?;
            held.0.insert((Arc::as_ptr(texture).addr(), *content)).then_some(texture)
        });
        let textures = textures.map(|it| it.rgba.len().saturating_add(it.rgba.len() / 3));
        meshes.chain(textures).fold(0, usize::saturating_add)
    }

    /// Triangles of all its meshes.
    pub fn triangles(&self) -> usize {
        self.meshes.iter().map(|mesh| mesh.indices.len() / 3).sum()
    }
}

/// The first extensions that are not in this engine. A name is free text, and an agent will read it,
/// so only those that look like one are repeated.
fn unknown_extensions(document: &gltf::Document) -> Vec<String> {
    let used = document.extensions_used().filter(|name| !KNOWN_EXTENSIONS.contains(name));
    let names: BTreeSet<_> = used
        .map(|name| {
            let is_plain = |it: char| it.is_ascii_alphanumeric() || it == '_';
            let is_name = name.len() <= MAX_IGNORED_LENGTH
                && ["KHR_", "EXT_"].iter().any(|start| name.starts_with(start))
                && name.chars().all(is_plain);
            if is_name { name.to_string() } else { "an extension of another maker".to_string() }
        })
        .collect();
    let has_more = names.len() > MAX_IGNORED;
    let more = has_more.then(|| "more extensions".to_string());
    names.into_iter().take(MAX_IGNORED).chain(more).collect()
}
