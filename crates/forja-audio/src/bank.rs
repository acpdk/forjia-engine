use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use forja_schema::{Diagnostic, Fade, Sounds};
use kira::Frame;
use kira::sound::static_sound::StaticSoundData;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

/// Longest sound, in seconds: it takes 230 MB of memory at 48 kHz.
pub const MAX_SOUND_SECONDS: usize = 600;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// Sample rates that recordings have, in hertz.
const FILE_RATES: std::ops::RangeInclusive<u32> = 8_000..=384_000;
const RESAMPLER_FRAMES: usize = 4_096;
const FORMATS: &str = "Use a mono or stereo WAV, FLAC, Ogg Vorbis or MP3 file.";

/// Every sound of a game in memory, ready to play at one sample rate.
pub struct SoundBank {
    pub(crate) rate: u32,
    pub(crate) cues: BTreeMap<String, Cue>,
    pub(crate) music: Option<StaticSoundData>,
}

/// What is heard when an event happens.
pub(crate) struct Cue {
    pub variants: Vec<StaticSoundData>,
    pub volume_db: f32,
    pub fade: Option<Fade>,
}

impl SoundBank {
    /// Reads every file of `sounds`, whose paths start at `folder`, and converts it to `rate`.
    /// A file that is used twice is kept once.
    ///
    /// # Errors
    /// Every file that cannot be played, with its place in the sounds file.
    pub fn load(sounds: &Sounds, folder: &Path, rate: u32) -> Result<Self, Vec<Diagnostic>> {
        let mut loader = Loader { folder, rate, loaded: BTreeMap::new(), found: Vec::new() };
        let cues = sounds.events.iter().map(|(kind, cue)| {
            let files = cue.files.iter().enumerate();
            let variants = files.filter_map(|(index, file)| {
                loader.load(&format!("events.{kind}.files[{index}]"), file, false)
            });
            let variants = variants.collect();
            (kind.clone(), Cue { variants, volume_db: cue.volume_db, fade: cue.fade })
        });
        let cues = cues.collect();
        let music = sounds.music.as_ref().and_then(|music| {
            let data = loader.load("music.file", &music.file, true)?;
            Some(data.volume(music.volume_db).loop_region(..))
        });
        if loader.found.is_empty() { Ok(Self { rate, cues, music }) } else { Err(loader.found) }
    }

    /// Samples per second of the sounds and of the mix.
    pub fn rate(&self) -> u32 {
        self.rate
    }
}

struct Loader<'a> {
    folder: &'a Path,
    rate: u32,
    loaded: BTreeMap<(&'a str, bool), StaticSoundData>,
    found: Vec<Diagnostic>,
}

impl<'a> Loader<'a> {
    fn load(&mut self, place: &str, file: &'a str, repeats: bool) -> Option<StaticSoundData> {
        if let Some(data) = self.loaded.get(&(file, repeats)) {
            return Some(data.clone());
        }
        match read(&self.folder.join(file), self.rate, repeats) {
            Ok(data) => {
                self.loaded.insert((file, repeats), data.clone());
                Some(data)
            }
            Err((reason, fix)) => {
                let message = format!("{file}: {reason}");
                self.found.push(Diagnostic::new("bad_sound", place, message, fix));
                None
            }
        }
    }
}

/// A file as frames at `rate`, or what is wrong with it and how to solve it.
fn read(path: &Path, rate: u32, repeats: bool) -> Result<StaticSoundData, (String, &'static str)> {
    const PLACE: &str = "Check the path; it starts at the folder of the sounds file.";
    let unreadable = |error: std::io::Error| (error.to_string(), PLACE);
    if !path.metadata().map_err(unreadable)?.is_file() {
        return Err(("not a regular file".to_string(), PLACE));
    }
    let mut bytes = Vec::new();
    let limit = MAX_FILE_BYTES.saturating_add(1);
    File::open(path)
        .map_err(unreadable)?
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err((format!("larger than {MAX_FILE_BYTES} bytes"), "Compress it or cut it."));
    }
    let mut data = StaticSoundData::from_cursor(Cursor::new(bytes))
        .map_err(|error| (error.to_string(), FORMATS))?;
    if !FILE_RATES.contains(&data.sample_rate) {
        return Err((format!("{} samples per second", data.sample_rate), "Export it at 48000 Hz."));
    }
    if data.frames.is_empty() || !data.frames.iter().all(is_finite) {
        return Err(("it has no sound, or samples that are not numbers".to_string(), FORMATS));
    }
    if data.frames.len() > MAX_SOUND_SECONDS.saturating_mul(data.sample_rate as usize) {
        return Err((format!("longer than {MAX_SOUND_SECONDS} seconds"), "Cut it."));
    }
    if data.sample_rate != rate {
        data.frames = resample(&data.frames, data.sample_rate as usize, rate as usize, repeats)
            .map_err(|error| (error.to_string(), "Export it at 48000 Hz."))?
            .into();
        data.sample_rate = rate;
    }
    Ok(data)
}

fn is_finite(frame: &Frame) -> bool {
    frame.left.is_finite() && frame.right.is_finite()
}

/// Converts once with a filter that is too slow to use while playing. A sound that repeats is
/// converted with one second of itself before and after, so that its end still meets its start.
fn resample(
    frames: &[Frame],
    from: usize,
    to: usize,
    repeats: bool,
) -> Result<Vec<Frame>, Box<dyn std::error::Error>> {
    let around = if repeats { from } else { 0 };
    let first = frames.len().saturating_sub(around.checked_rem(frames.len()).unwrap_or(0));
    let length = frames.len().saturating_add(around.saturating_mul(2));
    let input: Vec<f32> = frames
        .iter()
        .cycle()
        .skip(first)
        .take(length)
        .flat_map(|frame| [frame.left, frame.right])
        .collect();
    let input = InterleavedSlice::new(&input, 2, length)?;
    let mut resampler = Fft::<f32>::new(from, to, RESAMPLER_FRAMES, 2, FixedSync::Both)?;
    let output = resampler.process_all(&input, length, None)?.take_data();
    let wanted = frames.len().saturating_mul(to).div_ceil(from);
    let pairs = output.as_chunks::<2>().0.iter();
    let skipped = if repeats { to } else { 0 };
    Ok(pairs.skip(skipped).take(wanted).map(|[left, right]| Frame::new(*left, *right)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hertz: f64, rate: usize, frames: usize) -> Vec<Frame> {
        let radians = std::f64::consts::TAU * hertz / rate as f64;
        (0..frames).map(|i| Frame::from_mono((radians * i as f64).sin() as f32 * 0.5)).collect()
    }

    /// Strength of the difference between two sounds against the first, in decibels.
    fn error_db(wanted: &[Frame], found: &[Frame]) -> f64 {
        assert_eq!(wanted.len(), found.len());
        let energy = |values: &mut dyn Iterator<Item = f32>| {
            values.map(|value| f64::from(value).powi(2)).sum::<f64>()
        };
        let mut difference = wanted.iter().zip(found).map(|(a, b)| a.left - b.left);
        let mut signal = wanted.iter().map(|frame| frame.left);
        10.0 * (energy(&mut difference) / energy(&mut signal)).log10()
    }

    #[test]
    fn music_at_another_rate_keeps_its_quality_and_repeats_without_a_click() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (96_000, 48_000)] {
            // 1000 whole waves, so the end continues at the start.
            let found = resample(&sine(1_000.0, from, from), from, to, true).unwrap();
            let error = error_db(&sine(1_000.0, to, to), &found);
            assert!(error < -100.0, "{from} to {to}: {error} dB, edges included");
        }
    }

    #[test]
    fn a_short_loop_and_a_single_sound_keep_their_length() {
        assert_eq!(resample(&sine(441.0, 44_100, 100), 44_100, 48_000, true).unwrap().len(), 109);
        assert_eq!(resample(&sine(441.0, 44_100, 1), 44_100, 48_000, false).unwrap().len(), 2);
        let found = resample(&sine(1_000.0, 44_100, 44_100), 44_100, 48_000, false).unwrap();
        let middle = 1_000..47_000;
        let error = error_db(&sine(1_000.0, 48_000, 48_000)[middle.clone()], &found[middle]);
        assert!(error < -100.0, "{error} dB");
    }
}
