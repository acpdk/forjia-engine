use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use forja_core::{Game, controls_of};
use forja_platform::ControlMap;
use forja_render::Image;
use forja_schema::{InputLog, MAX_FILE_BYTES, Scene, parse_bindings, parse_input_log, parse_scene};
use serde_json::Value;

use crate::envelope::Envelope;

pub(crate) fn read_scene<G: Game>(game: &G, path: &str) -> Result<Scene, Envelope> {
    let scene = parse_scene(&read_text(path)?).map_err(|found| Envelope::bad_file(path, &found))?;
    let missing = game.check_scene(&scene);
    if missing.is_empty() { Ok(scene) } else { Err(Envelope::bad_file(path, &missing)) }
}

pub(crate) fn read_inputs<G: Game>(path: &str) -> Result<InputLog, Envelope> {
    parse_input_log(&read_text(path)?, &controls_of::<G>())
        .map_err(|found| Envelope::bad_file(path, &found))
}

/// Reads bindings and finds every control they name.
pub(crate) fn read_bindings<G: Game>(path: &str) -> Result<ControlMap, Envelope> {
    parse_bindings(&read_text(path)?, &controls_of::<G>())
        .and_then(|bindings| ControlMap::new(&bindings))
        .map_err(|found| Envelope::bad_file(path, &found))
}

fn read_text(path: &str) -> Result<String, Envelope> {
    let fail = |reason: String| Envelope::bad_input(format!("{path}: {reason}"), Value::Null);
    if !fs::metadata(path).map_err(|error| fail(error.to_string()))?.is_file() {
        return Err(fail("not a regular file".to_string()));
    }
    let file = File::open(path).map_err(|error| fail(error.to_string()))?;
    let mut text = String::new();
    let read = file
        .take(MAX_FILE_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .map_err(|error| fail(error.to_string()))?;
    if read as u64 > MAX_FILE_BYTES {
        return Err(fail(format!("larger than the limit of {MAX_FILE_BYTES} bytes")));
    }
    Ok(text)
}

/// Refuses a picture path that would destroy something else.
pub(crate) fn check_picture_path(path: &Path) -> Result<(), Envelope> {
    let is_png = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
    if is_png && fs::metadata(path).map_or(true, |found| found.is_file()) {
        return Ok(());
    }
    let summary = format!("{}: the output must be a file ending in .png", path.display());
    Err(Envelope::bad_input(summary, Value::Null))
}

/// Writes the picture beside `path` and then renames it, so a failure keeps the previous one.
pub(crate) fn write_png(path: &Path, image: &Image) -> Result<(), Envelope> {
    let mut partial = OsString::from(path);
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    encode_png(&partial, image).and_then(|()| Ok(fs::rename(&partial, path)?)).map_err(|error| {
        // The first error is the one to report; a leftover file is replaced next time.
        drop(fs::remove_file(&partial));
        Envelope::bad_input(format!("{}: {error}", path.display()), Value::Null)
    })
}

fn encode_png(path: &Path, image: &Image) -> Result<(), png::EncodingError> {
    let mut file = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(&mut file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.rgba)?;
    writer.finish()?;
    Ok(file.flush()?)
}
