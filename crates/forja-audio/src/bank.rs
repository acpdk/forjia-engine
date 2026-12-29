use std::collections::BTreeMap;
use std::io::{Cursor, ErrorKind};
use std::path::Path;

use forja_schema::{Diagnostic, Fade, SOUND_FIX, SOUND_RATE, Sounds};
use kira::sound::static_sound::StaticSoundData;

use crate::music::Track;

/// Most sound a game may have, in seconds, music included: it takes 460 MB of memory.
pub const MAX_SOUND_SECONDS: usize = 1_200;
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// Every sound of a game in memory, ready to play.
#[derive(Default)]
pub struct SoundBank {
    pub(crate) cues: BTreeMap<String, Cue>,
    pub(crate) loops: BTreeMap<String, LoopCue>,
    pub(crate) music: BTreeMap<String, Track>,
    /// Each file once, and the list that says what it is for.
    pub(crate) recordings: BTreeMap<String, StaticSoundData>,
    pub(crate) list: Option<Sounds>,
}

/// What is heard when an event happens.
pub(crate) struct Cue {
    pub variants: Vec<StaticSoundData>,
    pub volume_db: f32,
    pub fade: Option<Fade>,
}

/// A sound that lasts, with its recordings by rising `at`.
pub(crate) struct LoopCue {
    pub layers: Vec<LoopLayer>,
    pub volume_db: f32,
    pub fade: Option<Fade>,
}

pub(crate) struct LoopLayer {
    pub data: StaticSoundData,
    pub at: f32,
}

impl SoundBank {
    /// Reads every file of `sounds`, whose paths start at `folder`. A file that is used twice is
    /// kept once.
    ///
    /// # Errors
    /// Every file that cannot be played, with its place in the sounds file.
    pub fn load(sounds: &Sounds, folder: &Path) -> Result<Self, Vec<Diagnostic>> {
        let mut loader = Loader { folder, loaded: BTreeMap::new(), frames: 0, found: Vec::new() };
        let bank = Self::assemble(sounds, |place, file| loader.load(place, file));
        loader.check_music(sounds);
        if !loader.found.is_empty() {
            return Err(loader.found);
        }
        let loaded = loader.loaded.into_iter();
        let recordings = loaded.filter_map(|(file, data)| Some((file.to_string(), data?)));
        Ok(Self { recordings: recordings.collect(), list: Some(sounds.clone()), ..bank })
    }

    /// Gives each recording its use. `load` gets the place of a file in `sounds` and its path.
    pub(crate) fn assemble<'a>(
        sounds: &'a Sounds,
        mut load: impl FnMut(&str, &'a str) -> Option<StaticSoundData>,
    ) -> Self {
        let cues = sounds.events.iter().map(|(kind, cue)| {
            let files = cue.files.iter().enumerate();
            let variants = files
                .filter_map(|(index, file)| load(&format!("events.{kind}.files[{index}]"), file));
            let variants = variants.collect();
            (kind.clone(), Cue { variants, volume_db: cue.volume_db, fade: cue.fade })
        });
        let cues = cues.collect();
        let loops = sounds.loops.iter().map(|(name, cue)| {
            let layers = cue.layers.iter().enumerate().filter_map(|(index, layer)| {
                let data = load(&format!("loops.{name}.layers[{index}].file"), &layer.file)?;
                Some(LoopLayer { data: data.loop_region(..), at: layer.at })
            });
            let layers = layers.collect();
            (name.clone(), LoopCue { layers, volume_db: cue.volume_db, fade: cue.fade })
        });
        let loops = loops.collect();
        let music = sounds.all_music().filter_map(|(name, place, music)| {
            Some((name.to_string(), Track::new(&place, music, &mut load)?))
        });
        let music = music.collect();
        Self { cues, loops, music, ..Self::default() }
    }
}

struct Loader<'a> {
    folder: &'a Path,
    /// Nothing for a file that cannot be played, which is reported at its first use.
    loaded: BTreeMap<&'a str, Option<StaticSoundData>>,
    frames: usize,
    found: Vec<Diagnostic>,
}

impl<'a> Loader<'a> {
    fn load(&mut self, place: &str, file: &'a str) -> Option<StaticSoundData> {
        const MAX_FRAMES: usize = MAX_SOUND_SECONDS * SOUND_RATE as usize;
        if let Some(data) = self.loaded.get(file) {
            return data.clone();
        }
        // Nothing more is read above the limit, which would fill the memory.
        if self.frames > MAX_FRAMES {
            return None;
        }
        match read(&self.folder.join(file)) {
            Ok(data) => {
                self.frames = self.frames.saturating_add(data.frames.len());
                if self.frames > MAX_FRAMES {
                    self.found.push(Diagnostic::new(
                        "too_much_sound",
                        place,
                        format!("with this file the game has over {MAX_SOUND_SECONDS} seconds"),
                        "Shorten the music or remove files.",
                    ));
                }
                self.loaded.insert(file, Some(data.clone()));
                Some(data)
            }
            Err((reason, fix)) => {
                let message = format!("{file}: {reason}");
                self.loaded.insert(file, None);
                self.found.push(Diagnostic::new("bad_sound", place, message, fix));
                None
            }
        }
    }

    /// Layers of another length would lose the step the first time that the music repeats.
    fn check_music(&mut self, sounds: &Sounds) {
        let frames_of = |file: &str| Some(self.loaded.get(file)?.as_ref()?.frames.len());
        for (_, place, music) in sounds.all_music() {
            for (index, layer) in music.layers.iter().enumerate() {
                if let (Some(wanted), Some(frames)) =
                    (frames_of(&music.file), frames_of(&layer.file))
                    && frames != wanted
                {
                    self.found.push(Diagnostic::new(
                        "uneven_layer",
                        format!("{place}.layers[{index}].file"),
                        format!(
                            "{} has {frames} samples and {} has {wanted}",
                            layer.file, music.file
                        ),
                        format!(
                            "Make both last the same: `ffmpeg -i in.flac -af \
                             apad=whole_len={wanted},atrim=end_sample={wanted} out.flac`."
                        ),
                    ));
                }
            }
        }
    }
}

/// The frames of a file, or what is wrong with it and how to solve it.
fn read(path: &Path) -> Result<StaticSoundData, (String, &'static str)> {
    const PLACE: &str = "Check the path; it starts at the folder of the sounds file.";
    let bytes = forja_files::read(path, MAX_FILE_BYTES).map_err(|error| {
        let fix = if error.kind() == ErrorKind::FileTooLarge { "Cut it." } else { PLACE };
        (error.to_string(), fix)
    })?;
    let data = StaticSoundData::from_cursor(Cursor::new(bytes))
        .map_err(|error| (error.to_string(), SOUND_FIX))?;
    if data.sample_rate != SOUND_RATE {
        let reason = format!("{} samples per second instead of {SOUND_RATE}", data.sample_rate);
        return Err((reason, SOUND_FIX));
    }
    if data.frames.is_empty() {
        return Err(("it has no sound".to_string(), SOUND_FIX));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_schema::parse_sounds;

    #[test]
    fn a_layer_of_another_length_is_reported_with_the_length_it_needs() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/minimal/sounds");
        let sounds = r#"{"format": 1, "tracks": {"battle": {"file": "music.flac", "layers": [
            {"file": "music.flac", "from": 0}, {"file": "coin_1.flac", "from": 0.5}]}}}"#;
        let found = SoundBank::load(&parse_sounds(sounds).unwrap(), &folder).err().unwrap();
        let [found] = &found[..] else { panic!("{found:?}") };
        assert_eq!((found.code, &*found.path), ("uneven_layer", "tracks.battle.layers[1].file"));
        let frames = read(&folder.join("music.flac")).unwrap().frames.len();
        assert!(found.fix.contains(&format!("atrim=end_sample={frames} ")), "{found:?}");
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn a_file_that_cannot_be_played_is_reported_with_its_place() {
        let good = include_bytes!("../../../games/minimal/sounds/coin_1.flac");
        // Bits 1 to 3 of byte 20 are the channels, less one.
        let mut six_channels = good.to_vec();
        six_channels[20] |= 0b1010;
        let files = [
            ("cd.flac", include_bytes!("cd_rate.flac").to_vec(), "44100 samples per second"),
            ("six.flac", six_channels, ""),
            ("cut.flac", good[..good.len() / 2].to_vec(), ""),
            ("header.flac", good[..30].to_vec(), ""),
            ("text.flac", b"not a sound".to_vec(), ""),
            ("nothing.flac", Vec::new(), ""),
        ];
        let folder = std::env::temp_dir().join(format!("forja-audio-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("good.flac"), good).unwrap();
        for (name, bytes, _) in &files {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        let names: Vec<&str> = files.iter().map(|(name, ..)| *name).collect();
        let sounds = format!(
            r#"{{"format": 1, "events": {{"hit": {{"files": {:?}}}}},
                "loops": {{"engine": {{"layers": [{{"file": "gone.flac"}}, {{"file": "gone.flac", "at": 2}}]}}}},
                "music": {{"file": "missing.flac"}}}}"#,
            [&["good.flac"], &names[..]].concat(),
        );
        let found = SoundBank::load(&parse_sounds(&sounds).unwrap(), &folder).err().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let places: Vec<_> = found.iter().map(|d| d.path.clone()).collect();
        let wanted = (1..=files.len()).map(|index| format!("events.hit.files[{index}]"));
        let wanted: Vec<_> = wanted
            .chain(["loops.engine.layers[0].file".to_string(), "music.file".to_string()])
            .collect();
        assert_eq!(places, wanted, "{found:?}");
        for ((_, _, reason), found) in files.iter().zip(&found) {
            assert!(found.message.contains(reason), "{found:?}");
        }
    }
}
