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
/// Most kinds of event with a sound, and most loops.
pub const MAX_CUES: usize = 1_000;
/// Most files of one kind of event.
pub const MAX_VARIANTS: usize = 16;
/// Most files of one loop.
pub const MAX_LAYERS: usize = 8;
/// Track that is heard until the rules ask for another: the one in `music`.
pub const USUAL_MUSIC: &str = "music";
/// Longest change from one track of music to another, in seconds.
pub const MAX_MUSIC_FADE: f32 = 60.0;
/// Loudest volume, in decibels.
pub const MAX_VOLUME_DB: f32 = 12.0;
/// Volume at which nothing is heard, in decibels.
pub const SILENCE_DB: f32 = -60.0;

/// What a game sounds like. Sounds follow the events and the loops of the rules and never change
/// the game.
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
    /// For each sound that lasts, such as `engine`, what is heard while `Game::sound_loops` gives it.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_CUES))]
    pub loops: BTreeMap<String, LoopCue>,
    /// Music that repeats without a gap during the whole game, or until `Game::music` asks for one of
    /// `tracks`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<Music>,
    /// More music, such as `battle`, each heard while `Game::music` asks for it by its name.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_CUES))]
    pub tracks: BTreeMap<String, Music>,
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

/// A sound that repeats without a gap and changes with the value the rules give, such as the turns
/// of an engine per minute.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoopCue {
    /// One or more recordings, by rising `at`. Between two of them both are heard, each more the
    /// nearer the value is.
    #[schemars(length(min = 1, max = MAX_LAYERS))]
    pub layers: Vec<LoopLayer>,
    /// Change of volume in decibels: 0 leaves it as recorded, -6 is about half as strong.
    #[serde(default)]
    #[schemars(range(min = SILENCE_DB, max = MAX_VOLUME_DB))]
    pub volume_db: f32,
    /// How it gets quieter with distance; equally loud everywhere when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<Fade>,
}

/// One recording of a loop.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoopLayer {
    /// The audio file; its end continues at its start.
    pub file: String,
    /// The value it was recorded at, above 0, such as 3000 turns per minute. At another value it
    /// sounds faster and higher, or slower and lower, in proportion.
    #[serde(default = "one")]
    pub at: f32,
}

fn one() -> f32 {
    1.0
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

/// Music that repeats, with layers that come and go with the tension of the game.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Music {
    /// The audio file; its end continues at its start.
    pub file: String,
    /// Change of volume in decibels.
    #[serde(default)]
    #[schemars(range(min = SILENCE_DB, max = MAX_VOLUME_DB))]
    pub volume_db: f32,
    /// Seconds that it takes to replace the music before it, which fades out meanwhile. When silence
    /// follows, it fades out in this time.
    #[serde(default = "two", skip_serializing_if = "is_two")]
    #[schemars(range(min = 0.0, max = MAX_MUSIC_FADE))]
    pub fade_s: f32,
    /// Whether it goes on where it was left when it comes back. Otherwise it starts again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resumes: bool,
    /// Recordings that are heard together with `file`, always in step with it, by the tension that
    /// the rules give. Each lasts exactly as long as `file`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_LAYERS))]
    pub layers: Vec<MusicLayer>,
}

/// One more recording of a piece of music, such as its drums.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MusicLayer {
    /// The audio file, as long as the one of the music.
    pub file: String,
    /// The tension at which it is silent, from 0 to 1.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub from: f32,
    /// The tension at which it is heard as recorded, from 0 to 1. Below `from`, the layer leaves when
    /// the tension rises.
    #[serde(default = "one")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub to: f32,
}

impl MusicLayer {
    /// How far this layer is from silent, 0, to as recorded, 1, at this tension.
    pub fn way(&self, tension: f32) -> f32 {
        ((tension - self.from) / (self.to - self.from)).clamp(0.0, 1.0)
    }
}

fn two() -> f32 {
    2.0
}

fn is_two(seconds: &f32) -> bool {
    *seconds == two()
}

impl Sounds {
    /// All the music by its name, with its place in the file.
    pub fn all_music(&self) -> impl Iterator<Item = (&str, String, &Music)> {
        let usual = self.music.iter().map(|it| (USUAL_MUSIC, USUAL_MUSIC.to_string(), it));
        usual.chain(self.tracks.iter().map(|(name, it)| (&**name, format!("tracks.{name}"), it)))
    }

    /// Every rule the types cannot express that these sounds break.
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, &mut found);
        for (path, count) in [
            ("events", self.events.len()),
            ("loops", self.loops.len()),
            ("tracks", self.tracks.len()),
        ] {
            if count > MAX_CUES {
                found.push(Diagnostic::new(
                    "too_many_sounds",
                    path,
                    format!("{count} sounds, the limit is {MAX_CUES}"),
                    "Keep only what the player must hear.",
                ));
                return found;
            }
        }
        for (kind, cue) in &self.events {
            let path = format!("events.{kind}");
            check_name(&path, kind, &mut found);
            cue.validate(&path, &mut found);
        }
        for (name, cue) in &self.loops {
            let path = format!("loops.{name}");
            check_name(&path, name, &mut found);
            cue.validate(&path, &mut found);
        }
        for name in self.tracks.keys() {
            let path = format!("tracks.{name}");
            check_name(&path, name, &mut found);
            if name == USUAL_MUSIC {
                found.push(Diagnostic::new(
                    "bad_name",
                    path,
                    "`music` is the name of the track in `music`",
                    "Give this one another name, such as `battle`.",
                ));
            }
        }
        for (_, path, music) in self.all_music() {
            music.validate(&path, &mut found);
        }
        found
    }
}

impl Music {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        check_file(&format!("{path}.file"), &self.file, found);
        check_volume(&format!("{path}.volume_db"), self.volume_db, found);
        if !(0.0..=MAX_MUSIC_FADE).contains(&self.fade_s) {
            found.push(Diagnostic::new(
                "bad_fade",
                format!("{path}.fade_s"),
                format!("{} is outside 0 to {MAX_MUSIC_FADE} seconds", self.fade_s),
                "Use 2 for a calm change, or 0.3 for a sudden one.",
            ));
        }
        if self.layers.len() > MAX_LAYERS {
            found.push(Diagnostic::new(
                "bad_file_count",
                format!("{path}.layers"),
                format!("{} layers, the limit is {MAX_LAYERS}", self.layers.len()),
                "Mix some of them into one file.",
            ));
            return;
        }
        for (index, layer) in self.layers.iter().enumerate() {
            let path = format!("{path}.layers[{index}]");
            check_file(&format!("{path}.file"), &layer.file, found);
            let is_good = [layer.from, layer.to].iter().all(|it| (0.0..=1.0).contains(it));
            if !is_good || layer.from == layer.to {
                found.push(Diagnostic::new(
                    "bad_layer",
                    path,
                    format!("`from` is {} and `to` is {}", layer.from, layer.to),
                    "Use two different numbers from 0 to 1, such as {\"from\": 0.3, \"to\": 0.6}.",
                ));
            }
        }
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
        check_fade(&format!("{path}.fade"), self.fade, found);
    }
}

impl LoopCue {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        if !(1..=MAX_LAYERS).contains(&self.layers.len()) {
            found.push(Diagnostic::new(
                "bad_file_count",
                format!("{path}.layers"),
                format!("{} layers, it must have 1 to {MAX_LAYERS}", self.layers.len()),
                "Name at least one audio file, or remove the loop.",
            ));
        } else {
            let mut last = 0.0;
            for (index, layer) in self.layers.iter().enumerate() {
                check_file(&format!("{path}.layers[{index}].file"), &layer.file, found);
                if !(layer.at > last && layer.at.is_finite()) {
                    found.push(Diagnostic::new(
                        "bad_layer",
                        format!("{path}.layers[{index}].at"),
                        format!("{} is not above {last}", layer.at),
                        "Sort the layers by `at`, from the lowest, which is above 0.",
                    ));
                }
                last = layer.at;
            }
        }
        check_volume(&format!("{path}.volume_db"), self.volume_db, found);
        check_fade(&format!("{path}.fade"), self.fade, found);
    }
}

fn check_fade(path: &str, fade: Option<Fade>, found: &mut Vec<Diagnostic>) {
    let is_good = |fade: Fade| fade.from >= 0.0 && fade.from < fade.to && fade.to <= MAX_COORDINATE;
    if !fade.is_none_or(is_good) {
        found.push(Diagnostic::new(
            "bad_fade",
            path,
            format!("it needs 0 <= `from` < `to` <= {MAX_COORDINATE}"),
            "Use metres, such as {\"from\": 5, \"to\": 40}.",
        ));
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
            "events": {"hit": {"files": ["a.flac", "../b.flac"], "fade": {"from": 0, "to": 9}}},
            "loops": {"engine": {"layers": [{"file": "a.flac"}, {"file": "b.flac", "at": 3}],
                "fade": {"from": 1, "to": 2}}},
            "tracks": {"battle": {"file": "b.flac", "fade_s": 0.5, "resumes": true,
                "layers": [{"file": "a.flac", "from": 0.3}, {"file": "a.flac", "from": 1, "to": 0}]}}});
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
            ("/loops/engine/layers", json!([]), "bad_file_count", "loops.engine.layers"),
            ("/loops/engine/layers/1/file", json!("b"), "not_flac", "loops.engine.layers[1].file"),
            ("/loops/engine/layers/1/at", json!(1), "bad_layer", "loops.engine.layers[1].at"),
            ("/loops/engine/layers/1/at", json!(1e39), "bad_shape", "loops.engine.layers[1].at"),
            ("/loops/engine/fade/to", json!(1), "bad_fade", "loops.engine.fade"),
            ("/music/file", json!(""), "bad_path", "music.file"),
            ("/music/volume_db", json!(13), "bad_volume", "music.volume_db"),
            ("/music/volume_db", json!(-61), "bad_volume", "music.volume_db"),
            ("/tracks", json!({"music": {"file": "a.flac"}}), "bad_name", "tracks.music"),
            ("/tracks", json!({"Boss": {"file": "a.flac"}}), "bad_name", "tracks.Boss"),
            ("/tracks/battle/file", json!("b.ogg"), "not_flac", "tracks.battle.file"),
            ("/tracks/battle/fade_s", json!(-1), "bad_fade", "tracks.battle.fade_s"),
            ("/tracks/battle/fade_s", json!(61), "bad_fade", "tracks.battle.fade_s"),
            (
                "/tracks/battle/layers",
                json!(vec![json!({"file": "a.flac", "from": 0}); 9]),
                "bad_file_count",
                "tracks.battle.layers",
            ),
            (
                "/tracks/battle/layers/0/file",
                json!("a"),
                "not_flac",
                "tracks.battle.layers[0].file",
            ),
            ("/tracks/battle/layers/0/from", json!(1), "bad_layer", "tracks.battle.layers[0]"),
            ("/tracks/battle/layers/1/to", json!(-0.1), "bad_layer", "tracks.battle.layers[1]"),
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
