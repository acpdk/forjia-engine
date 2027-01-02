#![cfg_attr(target_arch = "wasm32", allow(dead_code, reason = "a browser writes no files"))]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Display;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use forja_assets::Font;
use forja_audio::{CHANNELS, SoundBank};
use forja_core::{Game, controls_of};
use forja_platform::ControlMap;
use forja_render::Image;
use forja_schema::{
    Bindings, Diagnostic, InputLog, MAX_FILE_BYTES, Promises, SOUND_RATE, Scene, limit,
    parse_bindings, parse_input_log, parse_promises, parse_scene, parse_sounds,
};
use serde_json::Value;

use crate::art::find_missing;
use crate::envelope::Envelope;
use crate::levels::read_regions;

/// The scene that `text`, read from `path`, says, with its regions. It adds their size to `bytes`.
pub(crate) fn scene_of<G: Game>(
    game: &G,
    path: &str,
    text: &str,
    bytes: &mut usize,
) -> Result<Scene, Envelope> {
    let mut scene = parse_scene(text).map_err(|found| Envelope::bad_file(path, &found))?;
    let folder = Path::new(path).parent().unwrap_or(Path::new(""));
    for (name, land) in &mut scene.lands {
        let read = forja_assets::load_heights(folder, &land.heights).map_err(|error| {
            let at = format!("lands.{name}.heights");
            let found = Diagnostic::new("bad_heights", at, error.message, error.fix);
            Envelope::bad_file(path, &[found])
        })?;
        land.read = Some(std::sync::Arc::new(read));
    }
    for (name, copies) in &mut scene.copies {
        let refuse = |message: String| {
            let at = format!("copies.{name}.file");
            let fix = "Write a JSON list of `[x, y, z, turn, size]`.";
            Envelope::bad_file(path, &[Diagnostic::new("bad_copies", at, message, fix)])
        };
        let text = read_text(&folder.join(&copies.file).display().to_string())?;
        let read = serde_json::from_str(&text).map_err(|error| refuse(error.to_string()))?;
        copies.read = Some(std::sync::Arc::new(read));
    }
    let wrong = scene.check_places();
    if !wrong.is_empty() {
        return Err(Envelope::bad_file(path, &wrong));
    }
    read_regions(path, &mut scene, bytes)?;
    let mut missing = game.check_scene(&scene);
    if !scene.menus.is_empty() && G::MENU_CONTROLS.is_none() {
        missing.push(Diagnostic::new(
            "menus_without_controls",
            "menus",
            "the rules do not say which actions move in a menu",
            "Set `Game::MENU_CONTROLS`, or remove the menus.",
        ));
    }
    if G::SIGHT.is_some() && scene.regions.is_some() {
        missing.push(Diagnostic::new(
            "regions_with_sight",
            "regions",
            "regions follow one place, and in a game with `Game::SIGHT` each player is in another",
            "Put everything in `entities`: each player already has only what is near.",
        ));
    }
    if missing.is_empty() { Ok(scene) } else { Err(Envelope::bad_file(path, &missing)) }
}

pub(crate) fn read_inputs<G: Game>(path: &str) -> Result<InputLog, Envelope> {
    parse_input_log(&read_text(path)?, &controls_of::<G>())
        .map_err(|found| Envelope::bad_file(path, &found))
}

pub(crate) fn read_promises(path: &str) -> Result<Promises, Envelope> {
    parse_promises(&read_text(path)?).map_err(|found| Envelope::bad_file(path, &found))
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
    let bytes = forja_files::read(Path::new(path), MAX_FILE_BYTES);
    let bytes = bytes.map_err(|error| fail(error.to_string()))?;
    String::from_utf8(bytes).map_err(|error| fail(error.utf8_error().to_string()))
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

pub(crate) fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), Envelope> {
    replace(path, |partial| fs::write(partial, bytes))
}

pub(crate) fn write_text(path: &Path, text: &str) -> Result<(), Envelope> {
    replace(path, |partial| fs::write(partial, text))
}

/// Writes text that nobody else in this computer may read, where that can be said.
#[cfg(all(feature = "online", not(target_arch = "wasm32")))]
pub(crate) fn write_secret(path: &Path, text: &str) -> Result<(), Envelope> {
    replace(path, |partial| {
        let mut options = File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(partial)?.write_all(text.as_bytes())
    })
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
