use std::io::Cursor;

use image::{ImageError, ImageReader, Limits};

use crate::source::{Source, not_self_contained};
use crate::{AssetError, MAX_TEXTURE_SIDE, Texture};

/// Most bytes all the textures of one model take when they are decoded.
const MAX_TOTAL_BYTES: usize = 1024 * 1024 * 1024;

/// Most textures of one model.
const MAX_TEXTURES: usize = 256;

/// Decodes every image of the file, in its order.
pub(crate) fn read_all(source: &Source) -> Result<Vec<Texture>, AssetError> {
    if source.document.images().len() > MAX_TEXTURES {
        return Err(AssetError::new(
            format!("the model has more than {MAX_TEXTURES} textures"),
            "Join several in one image.",
        ));
    }
    let mut total = 0_usize;
    let mut textures = Vec::new();
    for image in source.document.images() {
        let texture = match image.source() {
            gltf::image::Source::View { view, .. } => decode(source.view(&view)?),
            gltf::image::Source::Uri { .. } => Err(not_self_contained()),
        }?;
        total = total.saturating_add(texture.rgba.len());
        if total > MAX_TOTAL_BYTES {
            return Err(AssetError::new(
                format!("its textures take more than {MAX_TOTAL_BYTES} bytes"),
                "Use fewer or smaller textures; 2048 pixels a side is plenty for most models.",
            ));
        }
        textures.push(texture);
    }
    Ok(textures)
}

fn decode(bytes: &[u8]) -> Result<Texture, AssetError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| AssetError::broken(format!("a texture: {error}")))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_TEXTURE_SIDE);
    limits.max_image_height = Some(MAX_TEXTURE_SIDE);
    reader.limits(limits);
    let image = reader.decode().map_err(|error| match error {
        ImageError::Limits(_) => AssetError::new(
            format!("a texture is larger than {MAX_TEXTURE_SIDE} pixels a side"),
            "Make it smaller; 2048 pixels a side is plenty for most models.",
        ),
        ImageError::Unsupported(_) => AssetError::new(
            "a texture is not PNG or JPEG",
            "Export the model with PNG or JPEG textures.",
        ),
        error => AssetError::broken(format!("a texture: {error}")),
    })?;
    let image = image.into_rgba8();
    Ok(Texture { width: image.width(), height: image.height(), rgba: image.into_raw() })
}
