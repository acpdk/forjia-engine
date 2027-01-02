use std::io::Cursor;
use std::path::Path;

use png::{ColorType, Transformations};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::source::{Source, refuse_uri};
use crate::{AssetError, MAX_TEXTURE_SIDE, Texture};

/// Most bytes all the textures of one model take when they are decoded.
const MAX_TOTAL_BYTES: usize = 512 * 1024 * 1024;
/// Most textures of one model.
const MAX_TEXTURES: usize = 256;
const BYTES_PER_PIXEL: usize = 4;
/// Passes over a progressive JPEG. Usual encoders make 10; each takes time even when it is empty.
const MAX_JPEG_PASSES: usize = 12;
const PNG_START: &[u8] = b"\x89PNG";
const JPEG_START: &[u8] = &[0xFF, 0xD8];

impl Texture {
    /// Reads `file`, a PNG. Its path is relative to `folder`, uses `/` and does not leave it.
    ///
    /// # Errors
    /// When the file cannot be read, is damaged, is not a PNG or is larger than
    /// [`MAX_TEXTURE_SIDE`].
    pub fn load(folder: &Path, file: &str) -> Result<Self, AssetError> {
        let bytes = crate::source::read(folder, file)?;
        if !bytes.starts_with(PNG_START) {
            return Err(AssetError::new(
                "the file is not a PNG",
                "Save the image as PNG, which keeps every pixel as it is.",
            ));
        }
        let fix = "Save the image again as PNG, with at most 8192 pixels a side.";
        decode_png(&bytes, MAX_TOTAL_BYTES).map_err(|error| AssetError { fix, ..error })
    }

    /// The same for an image that does not need every pixel as it was: a PNG or a JPEG.
    ///
    /// # Errors
    /// Those of [`Self::load`].
    pub fn load_png_or_jpeg(folder: &Path, file: &str) -> Result<Self, AssetError> {
        let bytes = crate::source::read(folder, file)?;
        let fix = "Save the image again as PNG or JPEG, with at most 8192 pixels a side.";
        decode(&bytes, MAX_TOTAL_BYTES).map_err(|error| AssetError { fix, ..error })
    }
}

/// Decodes every image of the file, in its order.
pub(crate) fn read_all(source: &Source) -> Result<Vec<Texture>, AssetError> {
    if source.document.images().len() > MAX_TEXTURES {
        return Err(AssetError::new(
            format!("the model has more than {MAX_TEXTURES} textures"),
            "Join several in one image.",
        ));
    }
    let mut left = MAX_TOTAL_BYTES;
    let mut textures = Vec::new();
    for image in source.document.images() {
        let view = match image.source() {
            gltf::image::Source::View { view, .. } => view,
            gltf::image::Source::Uri { uri, .. } => return Err(refuse_uri(uri)),
        };
        let texture = decode(source.view(&view)?, left)?;
        left = left.saturating_sub(texture.rgba.len());
        textures.push(texture);
    }
    Ok(textures)
}

fn decode(bytes: &[u8], left: usize) -> Result<Texture, AssetError> {
    if bytes.starts_with(PNG_START) {
        decode_png(bytes, left)
    } else if bytes.starts_with(JPEG_START) {
        decode_jpeg(bytes, left)
    } else {
        Err(AssetError::new(
            "a texture is not PNG or JPEG",
            "Export the model with PNG or JPEG textures.",
        ))
    }
}

fn decode_png(bytes: &[u8], left: usize) -> Result<Texture, AssetError> {
    let broken = |error: png::DecodingError| AssetError::broken(format!("a PNG texture: {error}"));
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    // Both may be tiny in the file and huge once they are unpacked.
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(Transformations::normalize_to_color8() | Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(broken)?;
    let (width, height) = (reader.info().width, reader.info().height);
    check_size((width, height), left)?;
    let too_large = || AssetError::broken("a PNG texture has an impossible size");
    let mut pixels = vec![0; reader.output_buffer_size().ok_or_else(too_large)?];
    let decoded = reader.next_frame(&mut pixels).map_err(broken)?;
    pixels.truncate(decoded.buffer_size());
    let rgba = match decoded.color_type {
        ColorType::Rgba => pixels,
        ColorType::GrayscaleAlpha => {
            pixels.as_chunks::<2>().0.iter().flat_map(|&[grey, a]| [grey, grey, grey, a]).collect()
        }
        kind => return Err(AssetError::broken(format!("a PNG texture is {kind:?}"))),
    };
    finish(width, height, rgba)
}

fn decode_jpeg(bytes: &[u8], left: usize) -> Result<Texture, AssetError> {
    let broken = |error| AssetError::broken(format!("a JPEG texture: {error:?}"));
    let side = MAX_TEXTURE_SIDE as usize;
    // One pixel more, so that the limit is reported here and not as damage.
    let options = DecoderOptions::default()
        .set_max_width(side.saturating_add(1))
        .set_max_height(side.saturating_add(1))
        .jpeg_set_max_scans(MAX_JPEG_PASSES)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().map_err(broken)?;
    let size = decoder.dimensions();
    let size = size.and_then(|(w, h)| Some((u32::try_from(w).ok()?, u32::try_from(h).ok()?)));
    let (width, height) = size.unwrap_or_default();
    check_size((width, height), left)?;
    let rgba = decoder.decode().map_err(broken)?;
    finish(width, height, rgba)
}

/// Checks the size that a texture says it has before any memory is used for it.
fn check_size((width, height): (u32, u32), left: usize) -> Result<(), AssetError> {
    if width > MAX_TEXTURE_SIDE || height > MAX_TEXTURE_SIDE {
        return Err(AssetError::new(
            format!("a texture is larger than {MAX_TEXTURE_SIDE} pixels a side"),
            "Make it smaller; 2048 pixels a side is plenty for most models.",
        ));
    }
    if size_in_bytes(width, height) > left {
        return Err(AssetError::new(
            format!("its textures take more than {MAX_TOTAL_BYTES} bytes"),
            "Use fewer or smaller textures; 2048 pixels a side is plenty for most models.",
        ));
    }
    Ok(())
}

fn finish(width: u32, height: u32, rgba: Vec<u8>) -> Result<Texture, AssetError> {
    if rgba.is_empty() || rgba.len() != size_in_bytes(width, height) {
        return Err(AssetError::broken("a texture has fewer pixels than it says"));
    }
    Ok(Texture { width, height, rgba })
}

fn size_in_bytes(width: u32, height: u32) -> usize {
    (width as usize).saturating_mul(height as usize).saturating_mul(BYTES_PER_PIXEL)
}
