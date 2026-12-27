use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;

use forja_core::Game;
use forja_render::Image;
use forja_schema::{InputLog, MAX_FILE_BYTES, Scene, parse_input_log, parse_scene};
use serde_json::Value;

use crate::envelope::Envelope;

pub(crate) fn read_scene<G: Game>(game: &G, path: &str) -> Result<Scene, Envelope> {
    let scene = parse_scene(&read_text(path)?).map_err(|found| Envelope::bad_file(path, &found))?;
    let missing = game.check_scene(&scene);
    if missing.is_empty() { Ok(scene) } else { Err(Envelope::bad_file(path, &missing)) }
}

pub(crate) fn read_inputs<G: Game>(path: &str) -> Result<InputLog, Envelope> {
    parse_input_log(&read_text(path)?, G::ACTIONS).map_err(|found| Envelope::bad_file(path, &found))
}

fn read_text(path: &str) -> Result<String, Envelope> {
    let fail = |reason: String| Envelope::bad_input(format!("{path}: {reason}"), Value::Null);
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

pub(crate) fn write_png(path: &Path, image: &Image) -> Result<(), Envelope> {
    let fail =
        |error: String| Envelope::bad_input(format!("{}: {error}", path.display()), Value::Null);
    let file = File::create(path).map_err(|error| fail(error.to_string()))?;
    let mut file = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut file, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().map_err(|error| fail(error.to_string()))?;
    writer.write_image_data(&image.rgba).map_err(|error| fail(error.to_string()))?;
    writer.finish().map_err(|error| fail(error.to_string()))?;
    file.flush().map_err(|error| fail(error.to_string()))
}
