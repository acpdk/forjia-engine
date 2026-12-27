//! Whole path of a sound: from a file to the samples that reach the speakers.
#![allow(clippy::disallowed_methods, clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use forja_audio::{MAX_VOICES, Mixer, SoundBank};
use forja_schema::{Camera, Projection, Sounds, parse_sounds};

/// Stops the test when code inside `assert_no_alloc` asks for memory; only in development builds.
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
const FRONT: Camera = Camera {
    position: [0.0, 0.0, 10.0],
    target: [0.0; 3],
    projection: Projection::Orthographic { height: 10.0 },
};

/// A folder of its own for each test, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("forja-audio-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, rate: u32, channels: u16, samples: &[f32]) {
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut file = hound::WavWriter::create(self.0.join(name), spec).unwrap();
        samples.iter().for_each(|sample| file.write_sample(*sample).unwrap());
        file.finalize().unwrap();
    }

    fn load(&self, sounds: &str) -> SoundBank {
        SoundBank::load(&sounds_from(sounds), &self.0, RATE).ok().unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn sounds_from(events: &str) -> Sounds {
    parse_sounds(&format!("{{\"format\": 1, {events}}}")).unwrap()
}

#[test]
fn a_sound_is_heard_bit_by_bit_from_the_first_frame() {
    let folder = Folder::new("exact");
    let samples: Vec<f32> = (0..1_000).map(|i| (i as f32 * 0.7).sin() * 0.8).collect();
    folder.write("hit.wav", RATE, 1, &samples);
    let (mut mixer, mut voices) =
        Mixer::new(folder.load(r#""events": {"hit": {"files": ["hit.wav"]}}"#));
    let mut heard = vec![1.0; 2 * 1_200];
    voices.fill(&mut heard[..256]);
    assert!(heard[..256].iter().all(|sample| *sample == 0.0));
    mixer.play("hit", None, &FRONT);
    mixer.play("silent_event", None, &FRONT);
    heard.chunks_mut(256).for_each(|part| voices.fill(part));
    for (index, both) in heard.chunks(2).enumerate() {
        let wanted = samples.get(index).copied().unwrap_or(0.0);
        assert!((both[0] - wanted).abs() < 1e-6 && both[0] == both[1], "frame {index}");
    }
    assert_eq!((mixer.played()["hit"], mixer.dropped()), (1, 0));
    assert_eq!(mixer.limited_db(), 0.0);
}

#[test]
fn files_take_turns_and_come_from_their_side() {
    let folder = Folder::new("turns");
    folder.write("one.wav", RATE, 1, &[0.1; 64]);
    folder.write("two.wav", RATE, 1, &[0.2; 64]);
    let bank = folder.load(r#""events": {"step": {"files": ["one.wav", "two.wav"]}}"#);
    let (mut mixer, mut voices) = Mixer::new(bank);
    let mut heard = |x| {
        mixer.play("step", Some([x, 0.0, 0.0]), &FRONT);
        let mut samples = [0.0; 256];
        voices.fill(&mut samples);
        (samples[0], samples[1])
    };
    assert_eq!(heard(0.0), (0.1, 0.1));
    assert_eq!(heard(0.0), (0.2, 0.2));
    let (left, right) = heard(8.0);
    assert!(right > 2.0 * left && left > 0.0, "{left} {right}");
}

#[test]
fn music_repeats_without_a_gap() {
    let folder = Folder::new("music");
    let wave: Vec<f32> =
        (0..480).map(|i| (i as f32 * std::f32::consts::TAU / 48.0).sin()).collect();
    folder.write("music.wav", RATE, 1, &wave);
    let bank = folder.load(r#""music": {"file": "music.wav", "volume_db": -6}"#);
    let (_mixer, mut voices) = Mixer::new(bank);
    let mut heard = vec![0.0; 2 * 4_800];
    voices.fill(&mut heard);
    let gain = 10.0_f32.powf(-6.0 / 20.0);
    for (index, both) in heard.chunks(2).enumerate() {
        assert!((both[0] - wave[index % 480] * gain).abs() < 1e-5, "frame {index}");
    }
}

#[test]
fn too_many_loud_sounds_neither_clip_nor_ask_for_memory() {
    let folder = Folder::new("limit");
    folder.write("loud.wav", RATE, 2, &[0.9; 2 * 480]);
    let bank = folder.load(r#""events": {"hit": {"files": ["loud.wav"], "volume_db": 3}}"#);
    let (mut mixer, mut voices) = Mixer::new(bank);
    let mut samples = vec![0.0; 256];
    for _ in 0..10 {
        for _ in 0..MAX_VOICES + 10 {
            mixer.play("hit", Some([3.0, 0.0, 0.0]), &FRONT);
        }
        for _ in 0..6 {
            assert_no_alloc(|| voices.fill(&mut samples));
            assert!(samples.iter().all(|sample| sample.abs() <= 0.892));
        }
    }
    assert!(mixer.dropped() >= 10);
    assert!(mixer.limited_db() < -40.0);
    // Everything that ended has left room.
    let before = mixer.dropped();
    mixer.play("hit", None, &FRONT);
    assert_eq!(mixer.dropped(), before);
}

#[test]
fn a_file_that_cannot_be_played_is_reported_with_its_place() {
    let folder = Folder::new("bad");
    folder.write("good.wav", RATE, 1, &[0.1; 10]);
    folder.write("empty.wav", RATE, 1, &[]);
    folder.write("six.wav", RATE, 6, &[0.1; 12]);
    folder.write("nan.wav", RATE, 1, &[f32::NAN; 10]);
    folder.write("slow.wav", 100, 1, &[0.1; 10]);
    folder.write("long.wav", 8_000, 1, &vec![0.0; 8_000 * 600 + 1]);
    std::fs::write(folder.0.join("text.wav"), "not a sound").unwrap();
    let cut = std::fs::read(folder.0.join("good.wav")).unwrap();
    std::fs::write(folder.0.join("cut.wav"), &cut[..30]).unwrap();
    let bad = ["missing.wav", "empty.wav", "six.wav", "nan.wav", "slow.wav", "long.wav"];
    let bad = [&bad[..], &["text.wav", "cut.wav", "."]].concat();
    let files = [&["good.wav"], &bad[..]].concat();
    let sounds =
        format!(r#""events": {{"hit": {{"files": {files:?}}}}}, "music": {{"file": "x"}}"#);
    let found = SoundBank::load(&sounds_from(&sounds), Path::new(&folder.0), RATE).err().unwrap();
    let places: Vec<_> = found.iter().map(|d| d.path.clone()).collect();
    let wanted = (1..=bad.len()).map(|index| format!("events.hit.files[{index}]"));
    assert_eq!(places, wanted.chain(["music.file".to_string()]).collect::<Vec<_>>(), "{found:?}");
}
