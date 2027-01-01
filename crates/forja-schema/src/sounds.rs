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
/// Most tracks of music beside the usual one.
pub const MAX_TRACKS: usize = 32;
/// The name of the track in `music`, which is heard unless the rules say otherwise.
pub const USUAL_MUSIC: &str = "music";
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
    /// Music that repeats without a gap during the whole game, unless `Game::music` says otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<Music>,
    /// More music that repeats, by its name, such as `battle`. Each is heard while `Game::music` gives it.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_TRACKS))]
    pub tracks: BTreeMap<String, Music>,
    /// Rooms with echo, by the id of the entity with `room`. While the player hears from inside its
    /// box, the events and the loops sound as in a room of that size; the music does not change.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_CUES))]
    pub echoes: BTreeMap<String, RoomEcho>,
    /// Whether what is solid between the player and a sound takes all but its low tones.
    #[serde(default, skip_serializing_if = "is_false")]
    pub occlusion: bool,
    /// Whether the air takes the high tones of what is far.
    #[serde(default, skip_serializing_if = "is_false")]
    pub air_absorption: bool,
    /// Most decibels that the music gives to leave room for the events and the loops: only in the tones
    /// where both coincide, only as much as they need to be heard, and only while they last. 0 gives
    /// nothing, 8 is plenty.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = 0, max = MAX_VOLUME_DB))]
    pub music_ducking_db: f32,
}

fn is_false(it: &bool) -> bool {
    !it
}

fn is_zero(it: &f32) -> bool {
    *it == 0.0
}

/// How a room sounds. How long its echo lasts comes from its size and its walls.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoomEcho {
    /// What most of its walls are of.
    pub walls: Walls,
    /// Change of volume of the echo in decibels.
    #[serde(default)]
    #[schemars(range(min = SILENCE_DB, max = MAX_VOLUME_DB))]
    pub volume_db: f32,
}

/// What a wall does to sound. In a room of 6 x 3 x 6 metres the echo lasts from 3 seconds to a tenth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Walls {
    /// Tiles, glass and metal: long and bright, as in a swimming pool.
    Tile,
    /// Stone, brick and concrete, as in a church or a cave.
    Stone,
    /// Wood and plaster, as in a house.
    Wood,
    /// Curtains, carpets and people: almost no echo.
    Cloth,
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
    /// Each track by its name, with its place in the file.
    pub fn all_music(&self) -> impl Iterator<Item = (&str, String, &Music)> {
        let usual = self.music.iter().map(|it| (USUAL_MUSIC, USUAL_MUSIC.to_string(), it));
        usual.chain(self.tracks.iter().map(|(name, it)| (&**name, format!("tracks.{name}"), it)))
    }

    /// Every rule the types cannot express that these sounds break.
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, crate::FORMAT_VERSION, &mut found);
        for (path, count, limit) in [
            ("events", self.events.len(), MAX_CUES),
            ("loops", self.loops.len(), MAX_CUES),
            ("echoes", self.echoes.len(), MAX_CUES),
            ("tracks", self.tracks.len(), MAX_TRACKS),
        ] {
            if count > limit {
                found.push(Diagnostic::new(
                    "too_many_sounds",
                    path,
                    format!("{count} sounds, the limit is {limit}"),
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
            check_name(&format!("tracks.{name}"), name, &mut found);
        }
        if self.tracks.contains_key(USUAL_MUSIC) {
            found.push(Diagnostic::new(
                "bad_name",
                format!("tracks.{USUAL_MUSIC}"),
                "it is the name of the track in `music`",
                "Give this one another name, such as `battle`.",
            ));
        }
        for (_, path, music) in self.all_music() {
            check_file(&format!("{path}.file"), &music.file, &mut found);
            check_volume(&format!("{path}.volume_db"), music.volume_db, &mut found);
        }
        if !(0.0..=MAX_VOLUME_DB).contains(&self.music_ducking_db) {
            found.push(Diagnostic::new(
                "bad_volume",
                "music_ducking_db",
                format!("{} is outside 0 to {MAX_VOLUME_DB} decibels", self.music_ducking_db),
                "Use 0 for music that never changes, or 8 for effects that are always heard.",
            ));
        }
        for (room, echo) in &self.echoes {
            let path = format!("echoes.{room}");
            check_name(&path, room, &mut found);
            check_volume(&format!("{path}.volume_db"), echo.volume_db, &mut found);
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
    use super::MAX_TRACKS;
    use crate::parse_sounds;
    use serde_json::{Value, json};

    #[test]
    fn says_what_is_wrong_with_each_sound() {
        let good = json!({"format": 1, "occlusion": true, "air_absorption": true, "echoes": {"hall": {"walls": "stone"}}, "music": {"file": "m.flac", "volume_db": -12}, "music_ducking_db": 6,
            "events": {"hit": {"files": ["a.flac", "../b.flac"], "fade": {"from": 0, "to": 9}}},
            "loops": {"engine": {"layers": [{"file": "a.flac"}, {"file": "b.flac", "at": 3}],
                "fade": {"from": 1, "to": 2}}},
            "tracks": {"battle": {"file": "b.flac"}}});
        assert!(parse_sounds(&good.to_string()).is_ok());
        let many_tracks =
            (0..=MAX_TRACKS).map(|index| (format!("t{index}"), json!({"file": "a.flac"})));
        let many_tracks = Value::Object(many_tracks.collect());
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
            ("/echoes", json!({"Hall": {"walls": "wood"}}), "bad_name", "echoes.Hall"),
            ("/echoes/hall/walls", json!("jelly"), "bad_shape", "echoes.hall.walls"),
            (
                "/echoes/hall",
                json!({"walls": "wood", "volume_db": 13}),
                "bad_volume",
                "echoes.hall.volume_db",
            ),
            ("/music/volume_db", json!(-61), "bad_volume", "music.volume_db"),
            ("/tracks", json!({"music": {"file": "a.flac"}}), "bad_name", "tracks.music"),
            ("/tracks", json!({"Boss": {"file": "a.flac"}}), "bad_name", "tracks.Boss"),
            ("/tracks/battle/file", json!("b.ogg"), "not_flac", "tracks.battle.file"),
            ("/tracks", many_tracks, "too_many_sounds", "tracks"),
            ("/music_ducking_db", json!(-1), "bad_volume", "music_ducking_db"),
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
