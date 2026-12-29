use std::collections::BTreeSet;
use std::path::Path;

use forja_audio::{CHANNELS, Mixer, Volumes};
use forja_core::Game;
use forja_schema::{SOUND_RATE, USUAL_MUSIC};
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::files::{check_output_path, read_sounds, write_wav};
use crate::sound::{describe_mix, play_new_events, set_loops, warnings_of_limits};

/// `play` also goes on this long, so the last sound can end.
const SECONDS_AFTER_THE_END: u64 = 2;
/// Longest game that can be saved: 230 MB.
const MAX_SECONDS: u64 = 600;
/// Shown for a silent mix, whose level in decibels would be infinite.
const LOWEST_PEAK_DB: f32 = -120.0;

/// Plays an input log and saves the mix, each sound at the exact time of its tick.
pub(crate) fn listen<G: Game>(
    game: &G,
    files: &Files,
    sounds: &str,
    out: &Path,
) -> Result<Envelope, Envelope> {
    check_output_path(out, "wav")?;
    let (levels, inputs) = files.read(game)?;
    if inputs.ticks > MAX_SECONDS.saturating_mul(G::TICKS_PER_SECOND.into()) {
        let summary = format!("the input log lasts more than {MAX_SECONDS} seconds");
        return Err(Envelope::bad_input(summary, Value::Null)
            .with_next("Use a shorter input log that has the sounds to check."));
    }
    let (mut mixer, mut voices) = Mixer::new(read_sounds(sounds)?, Volumes::default());
    let tracks: BTreeSet<String> = mixer.music_asked().into_keys().collect();
    let mut replay = files.from.replay(game, &levels, &inputs)?;
    let first_tick = replay.world().ticks_played();
    let mut samples = Vec::new();
    let (mut silent_events, mut silent_loops) = (BTreeSet::new(), BTreeSet::new());
    let mut unknown_music = BTreeSet::new();
    mixer.set_music(replay.music());
    let mut fill_until = |samples: &mut Vec<f32>, tick: u64| {
        let filled = samples.len();
        samples.resize(samples_at(tick.saturating_sub(first_tick), G::TICKS_PER_SECOND), 0.0);
        if let Some(new) = samples.get_mut(filled..) {
            voices.fill(new);
        }
    };
    while replay.step() {
        let world = replay.world();
        fill_until(&mut samples, world.ticks_played());
        play_new_events(&mut mixer, world);
        let music = replay.music();
        mixer.set_music(music);
        let track = music.map(|music| music.track).filter(|track| *track != USUAL_MUSIC);
        unknown_music.extend(track.filter(|track| !tracks.contains(*track)));
        let loops = replay.sound_loops();
        set_loops(&mut mixer, &loops, world, G::TICK_SECONDS);
        let names = loops.iter().map(|each| each.sound);
        silent_loops.extend(names.filter(|name| !mixer.loops_heard().contains_key(*name)));
        let kinds = world.new_events().map(|event| event.kind);
        silent_events.extend(kinds.filter(|kind| !mixer.played().contains_key(*kind)));
    }
    set_loops(&mut mixer, &[], replay.world(), G::TICK_SECONDS);
    let tail = SECONDS_AFTER_THE_END.saturating_mul(G::TICKS_PER_SECOND.into());
    fill_until(&mut samples, replay.world().ticks_played().saturating_add(tail));
    write_wav(out, &samples)?;

    let peak = samples.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    let seconds = samples.len() as f64 / CHANNELS as f64 / f64::from(SOUND_RATE);
    let data = json!({
        "file": out.display().to_string(),
        "seconds": seconds,
        "rate": SOUND_RATE,
        "peak_db": decibels(peak).max(LOWEST_PEAK_DB),
        "mix": describe_mix(&mixer),
        "events_without_sound": silent_events,
        "loops_without_sound": silent_loops,
        "music_without_sound": unknown_music,
    });
    let envelope = Envelope::success(format!("Saved {seconds:.1} seconds of sound"), data);
    let unknown = unknown_music.iter().map(|track| {
        format!(
            "the rules asked for the music `{track}`, which is not in `tracks` of the sounds file"
        )
    });
    Ok(warnings(&mixer, peak).into_iter().chain(unknown).fold(envelope, Envelope::with_warning))
}

/// Samples of both channels in `tick` ticks.
pub(crate) fn samples_at(tick: u64, ticks_per_second: u32) -> usize {
    let frames = tick.saturating_mul(SOUND_RATE.into()).checked_div(ticks_per_second.into());
    usize::try_from(frames.unwrap_or(0)).unwrap_or(usize::MAX).saturating_mul(CHANNELS)
}

fn warnings(mixer: &Mixer, peak: f32) -> Vec<String> {
    let mut found = Vec::new();
    let music = mixer.music_asked();
    for (counts, problem) in [
        (mixer.played(), "these events have a sound and did not happen"),
        (mixer.loops_heard(), "these loops were never heard"),
        (&music, "this music was never heard"),
    ] {
        let never = counts.iter().filter(|(_, times)| **times == 0);
        let never: Vec<&str> = never.map(|(name, _)| name.as_str()).collect();
        if !never.is_empty() {
            found.push(format!("{problem}: {}", never.join(", ")));
        }
    }
    if peak == 0.0 {
        found.push("nothing is heard".to_string());
    }
    found.extend(warnings_of_limits(mixer));
    found
}

#[allow(clippy::disallowed_methods, reason = "a number for the reader, not for the game")]
fn decibels(strength: f32) -> f32 {
    20.0 * strength.log10()
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_core::{Input, Status, World};
    use forja_schema::{Diagnostic, MusicCue, Scene, SoundLoop};

    /// An engine that gets faster for a second and then wins, with a wind that has no file.
    struct Engine;

    impl Game for Engine {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, _: &mut World<()>, _: &Input<Self>) {}
        fn status(&self, world: &World<()>) -> Status {
            if world.tick() < 120 { Status::Playing } else { Status::Won }
        }
        fn sound_loops(&self, world: &World<()>) -> Vec<SoundLoop> {
            let value = 1.0 + world.tick() as f32 / 120.0;
            ["engine", "wind"]
                .map(|sound| SoundLoop { sound, entity: "car".to_string(), strength: 1.0, value })
                .into()
        }
    }

    /// Fights for a second after a second of calm, and then wins, which has music without a file.
    struct Fight;

    impl Game for Fight {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, _: &mut World<()>, _: &Input<Self>) {}
        fn status(&self, world: &World<()>) -> Status {
            if world.tick() < 240 { Status::Playing } else { Status::Won }
        }
        fn music(&self, world: &World<()>) -> Option<MusicCue> {
            match (self.status(world), world.tick()) {
                (Status::Playing, 0..120) => None,
                (Status::Playing, _) => Some(MusicCue { track: "battle", tension: 0.4 }),
                _ => Some(MusicCue { track: "victory", tension: 0.0 }),
            }
        }
    }

    /// Rings a bell and goes to a level that is seen from far away, in the same tick.
    struct Leaver;

    impl Game for Leaver {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, _: &Input<Self>) {
            if world.level().is_none() {
                world.emit("bell", "door");
                world.enter("far");
            }
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn a_sound_of_the_level_left_is_still_heard() {
        let folder = std::env::temp_dir().join(format!("forja-leave-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(folder.join(name), bytes).unwrap();
            folder.join(name).display().to_string()
        };
        let scene = |x: f32| {
            let scene = json!({"format": 1, "seed": 1, "background": [0, 0, 0], "levels": ["far"],
                "camera": {"position": [x, 1, 1], "target": [x, 0, 0],
                    "projection": {"kind": "orthographic", "height": 1}},
                "entities": [{"id": "door", "position": [x, 0, 0], "size": [1, 1, 1],
                    "color": [1, 1, 1]}]});
            scene.to_string()
        };
        write("tone.flac", include_bytes!("../../../games/minimal/sounds/caught.flac"));
        write("far.json", scene(1000.0).as_bytes());
        let files = Files {
            scene: write("scene.json", scene(0.0).as_bytes()),
            inputs: write("inputs.json", br#"{"format": 1, "ticks": 60, "spans": []}"#),
            from: Default::default(),
        };
        let sounds = write(
            "sounds.json",
            br#"{"format": 1, "events": {"bell": {"files": ["tone.flac"],
                "fade": {"from": 5, "to": 20}}}}"#,
        );
        let answer = listen(&Leaver, &files, &sounds, &folder.join("out.wav"));
        std::fs::remove_dir_all(&folder).unwrap();
        let answer: Value =
            serde_json::from_str(&answer.unwrap_or_else(|failure| failure).to_json()).unwrap();
        assert_eq!(answer["data"]["mix"]["played"]["bell"], 1, "{answer}");
        assert_eq!(answer["warnings"], json!([]), "{answer}");
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn the_rules_choose_the_music_and_listen_says_what_is_missing() {
        let folder = std::env::temp_dir().join(format!("forja-music-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(folder.join(name), bytes).unwrap();
            folder.join(name).display().to_string()
        };
        write("tone.flac", include_bytes!("../../../games/minimal/sounds/music.flac"));
        let files = Files {
            scene: write(
                "scene.json",
                br#"{"format": 1, "seed": 1, "background": [0, 0, 0], "camera": {"position":
                [0, 1, 1], "target": [0, 0, 0], "projection": {"kind": "orthographic", "height": 1}},
                "entities": []}"#,
            ),
            inputs: write("inputs.json", br#"{"format": 1, "ticks": 500, "spans": []}"#),
            from: Default::default(),
        };
        let sounds = write(
            "sounds.json",
            br#"{"format": 1, "music": {"file": "tone.flac"}, "tracks": {"battle":
                {"file": "tone.flac", "fade_s": 0.5, "layers": [{"file": "tone.flac", "from": 0.5}]}}}"#,
        );
        let out = folder.join("out.wav");
        let answer = listen(&Fight, &files, &sounds, &out).unwrap_or_else(|failure| failure);
        let samples: Vec<f32> =
            hound::WavReader::open(&out).unwrap().samples().map(Result::unwrap).collect();
        std::fs::remove_dir_all(&folder).unwrap();
        let answer: Value = serde_json::from_str(&answer.to_json()).unwrap();
        assert_eq!(
            answer["data"]["mix"]["music_asked_ticks"],
            json!({"battle": 120, "battle.layers[0]": 0, "music": 0}),
            "{answer}"
        );
        assert_eq!(answer["data"]["music_without_sound"], json!(["victory"]));
        let warnings = answer["warnings"].to_string();
        assert!(warnings.contains("music was never heard: battle.layers[0], music"), "{warnings}");
        assert!(warnings.contains("`victory`, which is not in `tracks`"), "{warnings}");
        let second = SOUND_RATE as usize * CHANNELS;
        let is_heard = |part: &[f32]| part.iter().any(|sample| sample.abs() > 0.01);
        assert!(samples[..second * 99 / 100].iter().all(|sample| *sample == 0.0));
        assert!(is_heard(&samples[second..second * 2]));
        assert!(samples[second * 51 / 20..].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn a_loop_is_heard_until_the_game_ends() {
        let folder = std::env::temp_dir().join(format!("forja-listen-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(folder.join(name), bytes).unwrap();
            folder.join(name).display().to_string()
        };
        write("tone.flac", include_bytes!("../../../games/minimal/sounds/music.flac"));
        let files = Files {
            scene: write(
                "scene.json",
                br#"{"format": 1, "seed": 1, "background": [0, 0, 0], "camera": {"position":
                [0, 1, 1], "target": [0, 0, 0], "projection": {"kind": "orthographic", "height": 1}},
                "entities": []}"#,
            ),
            inputs: write("inputs.json", br#"{"format": 1, "ticks": 500, "spans": []}"#),
            from: Default::default(),
        };
        let sounds = write(
            "sounds.json",
            br#"{"format": 1, "loops": {"engine": {"layers": [{"file": "tone.flac"}]},
                "rain": {"layers": [{"file": "tone.flac"}]}}}"#,
        );
        let out = folder.join("out.wav");
        let answer = listen(&Engine, &files, &sounds, &out).unwrap_or_else(|failure| failure);
        let samples: Vec<f32> =
            hound::WavReader::open(&out).unwrap().samples().map(Result::unwrap).collect();
        std::fs::remove_dir_all(&folder).unwrap();
        let answer: Value = serde_json::from_str(&answer.to_json()).unwrap();
        assert_eq!(
            answer["data"]["mix"]["loops_heard_ticks"],
            json!({"engine": 119, "rain": 0}),
            "{answer}"
        );
        assert_eq!(answer["data"]["loops_without_sound"], json!(["wind"]));
        assert!(answer["warnings"][0].as_str().unwrap().contains("never heard: rain"));
        let second = SOUND_RATE as usize * CHANNELS;
        assert!(samples[second / 2..second].iter().any(|sample| sample.abs() > 0.01));
        assert!(samples[second * 11 / 10..].iter().all(|sample| *sample == 0.0));
    }
}
