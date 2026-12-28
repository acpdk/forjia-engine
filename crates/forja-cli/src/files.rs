use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Display;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use forja_assets::Font;
use forja_audio::{CHANNELS, SoundBank};
use forja_core::{Game, controls_of};
use forja_platform::ControlMap;
use forja_render::Image;
use forja_schema::{
    Bindings, Diagnostic, InputLog, MAX_FILE_BYTES, SOUND_RATE, Scene, limit, parse_bindings,
    parse_input_log, parse_scene, parse_sounds,
};
use serde_json::Value;

use crate::art::find_missing;
use crate::envelope::Envelope;

/// The scene that `text`, read from `path`, says.
pub(crate) fn scene_of<G: Game>(game: &G, path: &str, text: &str) -> Result<Scene, Envelope> {
    let scene = parse_scene(text).map_err(|found| Envelope::bad_file(path, &found))?;
    let mut missing = game.check_scene(&scene);
    if !scene.menus.is_empty() && G::MENU_CONTROLS.is_none() {
        missing.push(Diagnostic::new(
            "menus_without_controls",
            "menus",
            "the rules do not say which actions move in a menu",
            "Set `Game::MENU_CONTROLS`, or remove the menus.",
        ));
    }
    if missing.is_empty() { Ok(scene) } else { Err(Envelope::bad_file(path, &missing)) }
}

pub(crate) fn read_inputs<G: Game>(path: &str) -> Result<InputLog, Envelope> {
    parse_input_log(&read_text(path)?, &controls_of::<G>())
        .map_err(|found| Envelope::bad_file(path, &found))
}

/// Reads bindings, and finds every control and every letter of `fonts` that they name.
pub(crate) fn read_bindings<G: Game>(
    path: &str,
    fonts: &BTreeMap<String, Font>,
) -> Result<ControlMap, Envelope> {
    parse_bindings(&read_text(path)?, &controls_of::<G>())
        .and_then(|bindings| {
            let found = check_labels(&bindings, fonts);
            if found.is_empty() { ControlMap::new(&bindings) } else { Err(found) }
        })
        .map_err(|found| Envelope::bad_file(path, &found))
}

fn check_labels(bindings: &Bindings, fonts: &BTreeMap<String, Font>) -> Vec<Diagnostic> {
    let labels =
        bindings.touch.iter().filter_map(|(name, area)| Some((name, area.label.as_ref()?)));
    let mistakes = labels.filter_map(|(name, label)| {
        let at = format!("touch.{name}.label");
        match fonts.get(&label.font) {
            Some(font) => find_missing(font, (&format!("{at}.text"), &label.font, &label.text)),
            None => Some(Diagnostic::new(
                "unknown_font",
                format!("{at}.font"),
                format!("`fonts` of the scene has no `{}`", label.font),
                "Add it to `fonts` of the scene with its file, or use a name from there.",
            )),
        }
    });
    mistakes.collect()
}

/// Reads a sounds file and every audio file it names.
pub(crate) fn read_sounds(path: &str) -> Result<SoundBank, Envelope> {
    let folder = Path::new(path).parent().unwrap_or(Path::new(""));
    parse_sounds(&read_text(path)?).and_then(|sounds| SoundBank::load(&sounds, folder)).map_err(
        |mut found| {
            limit(&mut found);
            Envelope::bad_file(path, &found)
        },
    )
}

pub(crate) fn read_text(path: &str) -> Result<String, Envelope> {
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

/// Refuses an output path that would destroy something else.
pub(crate) fn check_output_path(path: &Path, extension: &str) -> Result<(), Envelope> {
    let is_right = path.extension().is_some_and(|found| found.eq_ignore_ascii_case(extension));
    if is_right && fs::metadata(path).map_or(true, |found| found.is_file()) {
        return Ok(());
    }
    let summary = format!("{}: the output must be a file ending in .{extension}", path.display());
    Err(Envelope::bad_input(summary, Value::Null))
}

pub(crate) fn write_png(path: &Path, image: &Image) -> Result<(), Envelope> {
    replace(path, |partial| encode_png(partial, image))
}

pub(crate) fn write_text(path: &Path, text: &str) -> Result<(), Envelope> {
    replace(path, |partial| fs::write(partial, text))
}

/// Writes stereo sound without losing anything: 32-bit samples, left and right in turns.
pub(crate) fn write_wav(path: &Path, samples: &[f32]) -> Result<(), Envelope> {
    replace(path, |partial| {
        let mut file = hound::WavWriter::create(
            partial,
            hound::WavSpec {
                channels: CHANNELS as u16,
                sample_rate: SOUND_RATE,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            },
        )?;
        samples.iter().try_for_each(|sample| file.write_sample(*sample))?;
        file.finalize()
    })
}

/// Writes a file beside `path` and then renames it, so a failure keeps the previous one.
fn replace<E: Display + From<io::Error>>(
    path: &Path,
    write: impl FnOnce(&Path) -> Result<(), E>,
) -> Result<(), Envelope> {
    let mut partial = OsString::from(path);
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    // A link with that name would be followed, and what it leads to lost.
    drop(fs::remove_file(&partial));
    write(&partial).and_then(|()| Ok(fs::rename(&partial, path)?)).map_err(|error| {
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    #[expect(clippy::disallowed_methods, reason = "each run needs a folder of its own")]
    fn an_output_is_not_written_through_a_link() {
        let folder = std::env::temp_dir().join(format!("forja-link-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let [kept, out] = ["kept.txt", "out.json"].map(|name| folder.join(name));
        fs::write(&kept, "precious").unwrap();
        std::os::unix::fs::symlink(&kept, folder.join("out.json.partial")).unwrap();
        assert!(write_text(&out, "{}").is_ok());
        let read = |path| fs::read_to_string(path).unwrap();
        assert_eq!((read(&kept), read(&out)), ("precious".to_string(), "{}".to_string()));
        fs::remove_dir_all(&folder).unwrap();
    }
}
