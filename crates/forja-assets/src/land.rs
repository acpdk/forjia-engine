use std::path::Path;

use forja_schema::Heights;
use glam::Vec3;
use png::{ColorType, Transformations};

use crate::{AssetError, Material, Mesh, Model, Texture, TextureUse, Wrap};

/// Most heights in a row or a column.
const MAX_SIDE: u32 = 4_097;

/// Reads the heights of a ground from a grey PNG of 8 or 16 bits.
///
/// # Errors
/// When the file cannot be read, is not grey or is too small or too large.
pub fn load_heights(folder: &Path, file: &str) -> Result<Heights, AssetError> {
    let bytes = crate::source::read(folder, file)?;
    let broken = |error: png::DecodingError| AssetError::broken(format!("the heights: {error}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(&bytes[..]));
    decoder.set_transformations(Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(broken)?;
    let (width, height) = (reader.info().width, reader.info().height);
    if !(2..=MAX_SIDE).contains(&width) || !(2..=MAX_SIDE).contains(&height) {
        return Err(AssetError::new(
            format!("the heights measure {width} x {height}"),
            "Use from 2 to 4097 heights a side.",
        ));
    }
    let size = reader.output_buffer_size().unwrap_or_default();
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels).map_err(broken)?;
    pixels.truncate(info.buffer_size());
    let values = match (info.color_type, info.bit_depth) {
        (ColorType::Grayscale, png::BitDepth::Sixteen) => {
            pixels.as_chunks::<2>().0.iter().map(|it| u16::from_be_bytes(*it)).collect()
        }
        (ColorType::Grayscale, _) => {
            pixels.iter().map(|it| u16::from(*it).saturating_mul(257)).collect()
        }
        (kind, _) => {
            return Err(AssetError::new(
                format!("the heights are {kind:?} and not grey"),
                "Write them as a grey PNG of 16 bits.",
            ));
        }
    };
    Ok(Heights { columns: width as usize, values })
}

impl Model {
    /// The colours of a ground that fills a box of `size`. Its corners come from its heights.
    pub fn of_land(colors: Option<Texture>, size: Vec3) -> Self {
        let clamp = Wrap::Clamp;
        let color = TextureUse { index: 0, wrap_u: clamp, wrap_v: clamp, is_pixelated: false };
        let material = Material {
            base_texture: colors.is_some().then_some(color),
            metallic: 0.0,
            roughness: 1.0,
            ..Material::default()
        };
        Self {
            meshes: vec![Mesh { material, ..Mesh::default() }],
            textures: colors.map(std::sync::Arc::new).into_iter().collect(),
            rig: None,
            bounds: [size / -2.0, size / 2.0],
            ignored: Vec::new(),
        }
    }
}
