use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{check_format, check_name};
use crate::unique::unique_names;
use crate::{Diagnostic, MAX_COORDINATE};

/// Samples per second of every sound and of the mix.
pub const SOUND_RATE: u32 = 48_000;
/// How to solve a file that is not in the format of the engine.
pub const SOUND_FIX: &str =
    "Convert it: `ffmpeg -i in.wav -ar 48000 out.flac`, with `-ac 2` for more than two channels.";
/// Most kinds of event with a sound.
pub const MAX_CUES: usize = 1_000;
/// Most files of one kind of event.
pub const MAX_VARIANTS: usize = 16;
/// Loudest volume, in decibels.
pub const MAX_VOLUME_DB: f32 = 12.0;
/// Volume at which nothing is heard, in decibels.
pub const SILENCE_DB: f32 = -60.0;

/// What a game sounds like. Sounds follow the events the rules report and never change the game.
///
/// Every file is FLAC at 48000 samples per second, mono or stereo: it loses nothing, starts at once
/// and repeats without a gap. `ffmpeg -i in.wav -ar 48000 out.flac` converts any other. Its path is
/// relative to this file and uses `/`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sounds {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// For each kind of event, such as `coin_collected`, what is heard when it happens.
    #[serde(default, deserialize_with = "unique_names")]
    #[schemars(extend("maxProperties" = MAX_CUES))]
    pub events: BTreeMap<String, SoundCue>,
    /// Music that repeats without a gap during the whole game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<Music>,
}

/// What is heard when an event happens. It comes from the side where its entity is on the screen.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SoundCue {
    /// One or more files; they take turns, so that a frequent sound does not tire.
    #[schemars(length(min = 1, max = MAX_VARIANTS))]
    pub files: Vec<String>,
    /// Change of volume in decibels: 0 leaves it as recorded, -6 is about half as strong.
    #[serde(default)]
    #[schemars(range(min = SILENCE_DB, max = MAX_VOLUME_DB))]
    pub volume_db: f32,
    /// How it gets quieter with distance; equally loud everywhere when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<Fade>,
}

/// How a sound gets quieter with distance: from the camera when far things look smaller, or from
/// the point the camera looks at when they do not.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fade {
    /// Full volume up to this distance, in metres.
    pub from: f32,
    /// Silent from this distance on, in metres; above `from`.
    pub to: f32,
}

/// Music that repeats.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Music {
    /// The audio file; its end continues at its start.
    pub file: String,
    /// Change of volume in decibels.
    #[serde(default)]
    #[schemars(range(min = SILENCE_DB, max = MAX_VOLUME_DB))]
    pub volume_db: f32,
}

impl Sounds {
    /// Every rule the types cannot express that these sounds break.
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, &mut found);
        if self.events.len() > MAX_CUES {
            found.push(Diagnostic::new(
                "too_many_sounds",
                "events",
                format!("{} kinds of event, the limit is {MAX_CUES}", self.events.len()),
                "Keep only the events the player must hear.",
            ));
            return found;
        }
        for (kind, cue) in &self.events {
            let path = format!("events.{kind}");
            check_name(&path, kind, &mut found);
            cue.validate(&path, &mut found);
        }
        if let Some(music) = &self.music {
            check_file("music.file", &music.file, &mut found);
            check_volume("music.volume_db", music.volume_db, &mut found);
        }
        found
    }
}

impl SoundCue {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        if !(1..=MAX_VARIANTS).contains(&self.files.len()) {
            found.push(Diagnostic::new(
                "bad_file_count",
                format!("{path}.files"),
                format!("{} files, it must have 1 to {MAX_VARIANTS}", self.files.len()),
                "Name at least one audio file, or remove the event.",
            ));
        } else {
            for (index, file) in self.files.iter().enumerate() {
                check_file(&format!("{path}.files[{index}]"), file, found);
            }
        }
        check_volume(&format!("{path}.volume_db"), self.volume_db, found);
        let is_good = |fade: Fade| fade.from >= 0.0 && fade.from < fade.to;
        if self.fade.is_some_and(|fade| !is_good(fade) || fade.to > MAX_COORDINATE) {
            found.push(Diagnostic::new(
                "bad_fade",
                format!("{path}.fade"),
                format!("it needs 0 <= `from` < `to` <= {MAX_COORDINATE}"),
                "Use metres, such as {\"from\": 5, \"to\": 40}.",
            ));
        }
    }
}

/// A path that means the same file on every system and stays valid when the game is moved.
fn check_file(path: &str, file: &str, found: &mut Vec<Diagnostic>) {
    let is_portable = !file.is_empty() && !file.starts_with('/') && !file.contains(['\\', ':']);
    if !is_portable {
        found.push(Diagnostic::new(
            "bad_path",
            path,
            "it must be relative to this file and use `/`",
            "Write it like `sounds/coin.flac`.",
        ));
    } else if !file.ends_with(".flac") {
        found.push(Diagnostic::new("not_flac", path, "it must end in `.flac`", SOUND_FIX));
    }
}

fn check_volume(path: &str, volume_db: f32, found: &mut Vec<Diagnostic>) {
    if !(SILENCE_DB..=MAX_VOLUME_DB).contains(&volume_db) {
        found.push(Diagnostic::new(
            "bad_volume",
            path,
            format!("{volume_db} is outside {SILENCE_DB} to {MAX_VOLUME_DB} decibels"),
            "Use 0 for the volume of the file, or a negative number to lower it.",
        ));
    }
}

#[cfg(test)]
mod tests {
    use crate::parse_sounds;
    use serde_json::{Value, json};

    #[test]
    fn says_what_is_wrong_with_each_sound() {
        let good = json!({"format": 1, "music": {"file": "m.flac", "volume_db": -12},
            "events": {"hit": {"files": ["a.flac", "../b.flac"], "fade": {"from": 0, "to": 9}}}});
        assert!(parse_sounds(&good.to_string()).is_ok());
        let cases = [
            ("/format", json!(2), "unknown_format", "format"),
            ("/events/hit/files", json!([]), "bad_file_count", "events.hit.files"),
            ("/events/hit/files", json!(vec!["a.flac"; 17]), "bad_file_count", "events.hit.files"),
            ("/events/hit/files/1", json!("/a.flac"), "bad_path", "events.hit.files[1]"),
            ("/events/hit/files/0", json!("C:\\a"), "bad_path", "events.hit.files[0]"),
            ("/events/hit/files/1", json!("a.wav"), "not_flac", "events.hit.files[1]"),
            ("/events/hit/fade", json!({"from": 5, "to": 5}), "bad_fade", "events.hit.fade"),
            ("/events/hit/fade", json!({"from": -1, "to": 5}), "bad_fade", "events.hit.fade"),
            ("/events/hit/fade", json!({"from": 1, "to": 1e30}), "bad_fade", "events.hit.fade"),
            ("/events", json!({"Hit": {"files": ["a.flac"]}}), "bad_name", "events.Hit"),
            ("/music/file", json!(""), "bad_path", "music.file"),
            ("/music/volume_db", json!(13), "bad_volume", "music.volume_db"),
            ("/music/volume_db", json!(-61), "bad_volume", "music.volume_db"),
        ];
        for (pointer, value, code, path) in cases {
            let mut sounds: Value = good.clone();
            *sounds.pointer_mut(pointer).unwrap() = value;
            let found = parse_sounds(&sounds.to_string()).unwrap_err();
            let found: Vec<_> = found.iter().map(|d| (d.code, d.path.as_str())).collect();
            assert_eq!(found, [(code, path)], "{pointer}");
        }
    }
}
