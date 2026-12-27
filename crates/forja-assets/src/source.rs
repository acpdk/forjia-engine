use std::fs::File;
use std::io::Read;
use std::path::{Component, Path};

use gltf::json::Root;
use gltf::json::validation::Checked;
use gltf::{Document, Semantic};

use crate::AssetError;

/// Largest model file.
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Longest part of a path or of a reason that is repeated in a message.
const MAX_SHOWN: usize = 200;
const GLB_MAGIC: &[u8] = b"glTF";
/// Largest description of a model, without its triangles and textures. Each byte of it may take
/// a hundred in memory.
const MAX_DESCRIPTION_BYTES: u32 = 4 * 1024 * 1024;
/// Where a GLB says how long its description is.
const DESCRIPTION_LENGTH: std::ops::Range<usize> = 12..16;

/// A GLB file: the description of the model and the bytes it refers to.
pub(crate) struct Source {
    pub(crate) document: Document,
    bytes: Vec<u8>,
}

impl Source {
    pub(crate) fn new(bytes: &[u8]) -> Result<Self, AssetError> {
        if !bytes.starts_with(GLB_MAGIC) {
            return Err(AssetError::new(
                "the file is not a GLB",
                "Export the model as binary glTF (.glb), the only model format this engine reads.",
            ));
        }
        let length = bytes.get(DESCRIPTION_LENGTH).and_then(|it| it.try_into().ok());
        if length.map(u32::from_le_bytes).is_none_or(|length| length > MAX_DESCRIPTION_BYTES) {
            return Err(AssetError::new(
                format!("its description takes more than {MAX_DESCRIPTION_BYTES} bytes"),
                "Export it with fewer separate parts and without animations.",
            ));
        }
        let gltf::Gltf { document, blob } =
            gltf::Gltf::from_slice_without_validation(bytes).map_err(|error| explain(&error))?;
        check_references(document.as_json())?;
        let document =
            Document::from_json(document.into_json()).map_err(|error| explain(&error))?;
        for buffer in document.buffers() {
            if matches!(buffer.source(), gltf::buffer::Source::Uri(_)) {
                return Err(not_self_contained());
            }
        }
        Ok(Self { document, bytes: blob.unwrap_or_default() })
    }

    /// Bytes of a part of the file.
    pub(crate) fn view(&self, view: &gltf::buffer::View<'_>) -> Result<&[u8], AssetError> {
        let end = view.offset().checked_add(view.length());
        end.and_then(|end| self.bytes.get(view.offset()..end))
            .ok_or_else(|| AssetError::broken("a part of its data is out of place"))
    }
}

pub(crate) fn not_self_contained() -> AssetError {
    AssetError::new(
        "the model needs other files",
        "Export it as a single .glb with its data and textures inside.",
    )
}

/// Reads a file inside `folder`, so that a scene from elsewhere cannot name any other.
pub(crate) fn read(folder: &Path, file: &str) -> Result<Vec<u8>, AssetError> {
    let shown: String = file.chars().take(MAX_SHOWN).collect();
    let is_inside = Path::new(file).components().all(|part| matches!(part, Component::Normal(_)));
    if file.is_empty() || !is_inside || file.contains(['\\', ':']) {
        return Err(AssetError::new(
            format!("`{shown}` is not a path inside the folder of the scene"),
            "Put the model beside the scene, or in a folder there, and write the path with `/`.",
        ));
    }
    let fail = |reason: String| {
        AssetError::new(
            format!("{shown}: {reason}"),
            "Check the path; it starts at the folder of the scene.",
        )
    };
    let path = folder.join(file);
    if !std::fs::metadata(&path).map_err(|error| fail(error.to_string()))?.is_file() {
        return Err(fail("not a regular file".to_string()));
    }
    let file = File::open(path).map_err(|error| fail(error.to_string()))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| fail(error.to_string()))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(AssetError::new(
            format!("{shown} is larger than the limit of {MAX_BYTES} bytes"),
            "Export it with fewer triangles or smaller textures.",
        ));
    }
    Ok(bytes)
}

/// Finds the mistakes that make the validation or the reader of the `gltf` crate panic.
fn check_references(root: &Root) -> Result<(), AssetError> {
    let position = Checked::Valid(Semantic::Positions);
    let mut primitives = root.meshes.iter().flat_map(|mesh| &mesh.primitives);
    let has_positions = primitives.all(|primitive| {
        let accessor = primitive.attributes.get(&position);
        accessor.is_none_or(|accessor| accessor.value() < root.accessors.len())
    });
    let has_images = root.images.iter().all(|image| {
        image.uri.is_some() || (image.buffer_view.is_some() && image.mime_type.is_some())
    });
    if has_positions && has_images {
        return Ok(());
    }
    Err(AssetError::broken("a mesh or an image names data that does not exist"))
}

fn explain(error: &gltf::Error) -> AssetError {
    let text: String = error.to_string().chars().take(MAX_SHOWN).collect();
    if text.contains("extensionsRequired") {
        return AssetError::new(
            "the model needs a glTF extension this engine does not have, such as compressed meshes",
            "Export it without compression (no Draco, meshopt, KTX2 or WebP).",
        );
    }
    AssetError::broken(text)
}
