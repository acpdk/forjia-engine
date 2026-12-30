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
    read_heights(&crate::source::read(folder, file)?)
}

fn read_heights(bytes: &[u8]) -> Result<Heights, AssetError> {
    let broken = |error: png::DecodingError| AssetError::broken(format!("the heights: {error}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn png(color: ColorType, depth: png::BitDepth, [width, height]: [u32; 2]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        encoder.set_depth(depth);
        let mut writer = encoder.write_header().unwrap();
        let bytes_each = color.samples().saturating_mul(depth as usize / 8);
        let count =
            [width as usize, height as usize].into_iter().fold(bytes_each, usize::saturating_mul);
        let pixels: Vec<u8> = (0..count).map(|it| it as u8).collect();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[test]
    fn heights_are_read_from_grey_images_and_nothing_else() {
        use png::BitDepth::{Eight, Sixteen};
        let fine = read_heights(&png(ColorType::Grayscale, Sixteen, [3, 2])).unwrap();
        assert_eq!((fine.columns, fine.rows()), (3, 2));
        assert_eq!(fine.values, [0x0001, 0x0203, 0x0405, 0x0607, 0x0809, 0x0a0b]);
        let coarse = read_heights(&png(ColorType::Grayscale, Eight, [2, 2])).unwrap();
        assert_eq!(coarse.values, [0, 257, 514, 771]);
        for wrong in [
            png(ColorType::Rgb, Eight, [2, 2]),
            png(ColorType::Grayscale, Eight, [1, 2]),
            png(ColorType::Grayscale, Eight, [MAX_SIDE + 1, 2]),
            vec![1, 2, 3],
        ] {
            assert!(read_heights(&wrong).is_err());
        }
    }
}
