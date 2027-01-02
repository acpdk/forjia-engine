use std::io::ErrorKind;
use std::path::{Component, Path};

use gltf::json::validation::Checked;
use gltf::json::{Root, Value};
use gltf::{Document, Semantic};

use crate::AssetError;

/// Largest model file.
const MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Largest text file.
const MAX_TEXT_BYTES: usize = 256 * 1024;
/// Longest part of a path that is repeated in a message.
const MAX_SHOWN: usize = 200;
const GLB_MAGIC: &[u8] = b"glTF";
/// Largest description of a model, without its triangles and textures. Each byte of it may take
/// a hundred in memory.
const MAX_DESCRIPTION_BYTES: u32 = 4 * 1024 * 1024;
/// Where a GLB says how long it is.
const FILE_LENGTH: std::ops::Range<usize> = 8..12;
/// Bytes before the description.
const HEADER_BYTES: u32 = 20;
/// Most numbers in the limits of a list: a 4 by 4 matrix.
const MAX_LIMITS: usize = 16;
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
        let number =
            |at: std::ops::Range<usize>| Some(u32::from_le_bytes(bytes.get(at)?.try_into().ok()?));
        let is_whole = |length| length >= HEADER_BYTES && length as usize <= bytes.len();
        if !number(FILE_LENGTH).is_some_and(is_whole) {
            return Err(AssetError::broken("it is cut or says a wrong length"));
        }
        if number(DESCRIPTION_LENGTH).is_none_or(|length| length > MAX_DESCRIPTION_BYTES) {
            return Err(AssetError::new(
                format!("its description takes more than {MAX_DESCRIPTION_BYTES} bytes"),
                "Export it with fewer separate parts or fewer animations.",
            ));
        }
        let gltf::Gltf { document, blob } =
            gltf::Gltf::from_slice_without_validation(bytes).map_err(|error| explain(&error))?;
        check_references(document.as_json())?;
        let document =
            Document::from_json(document.into_json()).map_err(|error| explain(&error))?;
        for buffer in document.buffers() {
            if let gltf::buffer::Source::Uri(uri) = buffer.source() {
                return Err(refuse_uri(uri));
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

/// A GLB keeps its data in its binary part, not in text nor in other files.
pub(crate) fn refuse_uri(uri: &str) -> AssetError {
    let fix = "Export it as a single .glb with its data and textures in its binary part.";
    let message = if uri.starts_with("data:") {
        "the model has its data written as text, inside a `data:` URI"
    } else {
        "the model needs other files"
    };
    AssetError::new(message, fix)
}

/// Reads a file inside `folder`, so that a scene from elsewhere cannot name any other.
///
/// # Errors
/// When it cannot be read, is too large or is outside the folder.
pub fn read(folder: &Path, file: &str) -> Result<Vec<u8>, AssetError> {
    let shown: String = file.chars().take(MAX_SHOWN).collect();
    let is_inside = Path::new(file).components().all(|part| matches!(part, Component::Normal(_)));
    if file.is_empty() || !is_inside || file.contains(['\\', ':']) {
        return Err(AssetError::new(
            format!("`{shown}` is not a path inside the folder of the scene"),
            "Put the file beside the scene, or in a folder there, and write the path with `/`.",
        ));
    }
    let fail = |reason: String| {
        AssetError::new(
            format!("{shown}: {reason}"),
            "Check the path; it starts at the folder of the scene.",
        )
    };
    let path = folder.join(file);
    // A link inside the folder may lead out of it.
    if !forja_files::is_inside(folder, &path).map_err(|error| fail(error.to_string()))? {
        return Err(fail("a link that leads out of the folder of the scene".to_string()));
    }
    forja_files::read(&path, MAX_BYTES).map_err(|error| match error.kind() {
        ErrorKind::FileTooLarge => AssetError::new(
            format!("{shown} is {error}"),
            "Export it with fewer triangles or smaller textures.",
        ),
        _ => fail(error.to_string()),
    })
}

/// Reads a text file inside `folder`, such as a material.
///
/// # Errors
/// When it cannot be read, is too large or is not text.
pub fn read_text(folder: &Path, file: &str) -> Result<String, AssetError> {
    let bytes = read(folder, file)?;
    if bytes.len() > MAX_TEXT_BYTES {
        let message = format!("the file takes more than {MAX_TEXT_BYTES} bytes");
        return Err(AssetError::new(message, "Split it, or remove what is not used."));
    }
    let fail = |_| AssetError::new("the file is not text", "Write it as UTF-8 text.");
    String::from_utf8(bytes).map_err(fail)
}

/// Finds the mistakes that make the validation or the reader of the `gltf` crate panic or take
/// very long.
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
    // The validation copies these for every mesh that uses the list.
    let is_short = |limits: &Option<Value>| {
        limits.as_ref().is_none_or(|it| it.as_array().is_some_and(|it| it.len() <= MAX_LIMITS))
    };
    let has_limits = root.accessors.iter().all(|it| is_short(&it.min) && is_short(&it.max));
    let mut channels = root.animations.iter().flat_map(|animation| &animation.channels);
    let has_targets = channels.all(|channel| {
        let target = &channel.target;
        target.node.value() < root.nodes.len() && matches!(target.path, Checked::Valid(_))
    });
    if has_positions && has_images && has_limits && has_targets {
        return Ok(());
    }
    Err(AssetError::broken(
        "a mesh, an image or an animation names something that does not exist or is wrong",
    ))
}

/// Says what is wrong without repeating the text of the file, because an agent will read it.
fn explain(error: &gltf::Error) -> AssetError {
    match error {
        gltf::Error::Deserialize(error) => AssetError::broken(format!(
            "its description has a mistake at column {}",
            error.column()
        )),
        gltf::Error::Validation(found) => {
            let Some((path, error)) = found.first() else {
                return AssetError::broken("its description has a mistake");
            };
            if path.as_str().starts_with("extensionsRequired") {
                return AssetError::new(
                    "the model needs a glTF extension this engine does not have, such as compressed meshes",
                    "Export it without compression (no Draco, meshopt, KTX2 or WebP).",
                );
            }
            // Only names of glTF itself come before a quote.
            let place = path.as_str().split('"').next().unwrap_or_default();
            AssetError::broken(format!("{}: {error}", place.trim_end_matches('[')))
        }
        error => AssetError::broken(error),
    }
}
