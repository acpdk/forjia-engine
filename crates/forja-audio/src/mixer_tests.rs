use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use forja_schema::{Fade, Projection};
use kira::Frame;
use kira::sound::static_sound::StaticSoundData;

use super::*;
use crate::bank::Cue;

/// Stops the test when code inside `assert_no_alloc` asks for memory.
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const FRONT: Camera = Camera {
    position: [0.0, 0.0, 10.0],
    target: [0.0; 3],
    projection: Projection::Orthographic { height: 10.0 },
};

fn sound(samples: impl IntoIterator<Item = f32>) -> StaticSoundData {
    StaticSoundData {
        sample_rate: SOUND_RATE,
        frames: samples.into_iter().map(Frame::from_mono).collect(),
        settings: Default::default(),
        slice: None,
    }
}

fn bank(variants: Vec<StaticSoundData>, volume_db: f32, fade: Option<Fade>) -> SoundBank {
    let cue = Cue { variants, volume_db, fade };
    SoundBank { cues: [("hit".to_string(), cue)].into(), ..SoundBank::default() }
}

#[test]
fn a_sound_is_heard_bit_by_bit_from_the_first_frame() {
    let samples: Vec<f32> = (0..1_000).map(|i| (i as f32 * 0.7).sin() * 0.8).collect();
    let (mut mixer, mut voices) =
        Mixer::new(bank(vec![sound(samples.clone())], 0.0, None), Volumes::default());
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
    let variants = vec![sound([0.1; 64]), sound([0.2; 64])];
    let (mut mixer, mut voices) = Mixer::new(bank(variants, 0.0, None), Volumes::default());
    let mut heard = |x| {
        mixer.play("hit", Some([x, 0.0, 0.0].into()), &FRONT);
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
    let wave: Vec<f32> =
        (0..480).map(|i| (i as f32 * std::f32::consts::TAU / 48.0).sin() * 0.8).collect();
    let gain = 10.0_f32.powf(-6.0 / 20.0);
    let music = [("music".to_string(), (sound(wave.clone()).frames, gain))].into();
    let bank = SoundBank { music, ..SoundBank::default() };
    let (mut mixer, mut voices) = Mixer::new(bank, Volumes::default());
    mixer.set_music(&[MusicTrack::default()]);
    let mut heard = vec![0.0; 2 * 4_800];
    voices.fill(&mut heard);
    for (index, both) in heard.chunks(2).enumerate() {
        assert!((both[0] - wave[index % 480] * gain).abs() < 1e-5, "frame {index}");
    }
}

#[test]
fn too_many_loud_sounds_neither_clip_nor_ask_for_memory() {
    let (mut mixer, mut voices) =
        Mixer::new(bank(vec![sound([0.9; 480])], 3.0, None), Volumes::default());
    let mut samples = vec![0.0; 256];
    for _ in 0..10 {
        for _ in 0..MAX_VOICES + 10 {
            mixer.play("hit", Some([3.0, 0.0, 0.0].into()), &FRONT);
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
fn a_sound_too_far_to_be_heard_is_silent_and_takes_no_voice() {
    let fade = Some(Fade { from: 1.0, to: 5.0 });
    let (mut mixer, mut voices) =
        Mixer::new(bank(vec![sound([0.5; 480])], 12.0, fade), Volumes::default());
    for _ in 0..=MAX_VOICES {
        mixer.play("hit", Some([900.0, 0.0, 0.0].into()), &FRONT);
    }
    let mut samples = [1.0; 256];
    voices.fill(&mut samples);
    assert_eq!(samples, [0.0; 256]);
    mixer.play("hit", Some([0.0; 3].into()), &FRONT);
    voices.fill(&mut samples);
    assert!(samples[0] > 0.8);
    assert_eq!(mixer.dropped(), 0);
}

#[test]
fn the_player_sets_the_volume_of_each_group() {
    let heard = |music, effects| {
        let mut bank = bank(vec![sound([0.5; 64])], 0.0, None);
        bank.music = [("music".to_string(), (sound([0.25; 64]).frames, 1.0))].into();
        let (mut mixer, mut voices) = Mixer::new(bank, Volumes { music, effects });
        mixer.set_music(&[MusicTrack::default()]);
        mixer.play("hit", None, &FRONT);
        let mut samples = [0.0; 64];
        voices.fill(&mut samples);
        samples[20]
    };
    let ten_decibels = 10.0_f32.powf(-0.5);
    for (music, effects, wanted) in [
        (1.0, 1.0, 0.75),
        (0.0, 1.0, 0.5),
        (1.0, 0.0, 0.25),
        (0.0, 0.0, 0.0),
        (0.5, 0.0, 0.25 * ten_decibels),
        (0.0, 0.01, 0.5 * 10.0_f32.powf(-59.0 / 20.0)),
    ] {
        assert!((heard(music, effects) - wanted).abs() < 1e-5, "{music} {effects}");
    }
}

#[test]
fn many_sounds_in_headphones_neither_clip_nor_ask_for_memory() {
    let cues = bank(vec![sound([0.9; 4_800])], 0.0, None);
    let (mut mixer, mut voices) = Mixer::new(cues, Volumes::default());
    mixer.use_headphones();
    for index in 0..MAX_VOICES {
        mixer.play("hit", Some([index as f32 / 25.0 - 5.0, 0.0, 0.0].into()), &FRONT);
    }
    let mut samples = [0.0; 256];
    for _ in 0..40 {
        assert_no_alloc(|| voices.fill(&mut samples));
        assert!(samples.iter().all(|sample| sample.abs() <= 0.892));
    }
    assert_eq!((samples, mixer.dropped()), ([0.0; 256], 0), "all have ended");
}

/// The power of what is not the tone of `per_second`, as a share of the tone, in decibels. The samples
/// have whole waves of it.
fn added_db(samples: &[f32], per_second: f32) -> f32 {
    let step = f64::from(per_second) * std::f64::consts::TAU / f64::from(SOUND_RATE);
    let count = samples.len() as f64;
    let (mut sine, mut cosine, mut whole) = (0.0, 0.0, 0.0);
    for (index, sample) in samples.iter().enumerate() {
        let (angle, sample) = (index as f64 * step, f64::from(*sample));
        sine += sample * angle.sin();
        cosine += sample * angle.cos();
        whole += sample * sample;
    }
    let tone = 2.0 * (sine * sine + cosine * cosine) / count;
    (10.0 * ((whole - tone).max(1e-12) / tone).log10()) as f32
}

fn left_of(voices: &mut Voices, frames: usize) -> Vec<f32> {
    let mut samples = vec![0.0; frames.saturating_mul(CHANNELS)];
    samples.chunks_mut(256).for_each(|part| voices.fill(part));
    samples.iter().step_by(CHANNELS).copied().collect()
}

#[test]
fn a_mix_that_is_too_loud_gets_no_new_tones() {
    let wave = |i: usize| (i as f32 * 50.0 * std::f32::consts::TAU / SOUND_RATE as f32).sin() * 0.9;
    let loud = sound((0..96_000).map(wave));
    let (mut mixer, mut voices) = Mixer::new(bank(vec![loud], 6.0, None), Volumes::default());
    mixer.play("hit", None, &FRONT);
    left_of(&mut voices, 24_000);
    let added = added_db(&left_of(&mut voices, 48_000), 50.0);
    assert!(mixer.limited_db() < -5.0 && added < -80.0, "{added}");
}

#[test]
fn music_that_is_too_loud_gets_no_new_tones_either() {
    let wave = |i: usize| (i as f32 * 50.0 * std::f32::consts::TAU / SOUND_RATE as f32).sin() * 0.9;
    let music = [("music".to_string(), (sound((0..48_000).map(wave)).frames, 2.0))].into();
    let bank = SoundBank { music, ..SoundBank::default() };
    let (mut mixer, mut voices) = Mixer::new(bank, Volumes::default());
    mixer.set_music(&[MusicTrack { track: "music", volume: 1.0, seconds: 0.0 }]);
    left_of(&mut voices, 24_000);
    let added = added_db(&left_of(&mut voices, 48_000), 50.0);
    assert!(mixer.limited_db() < -5.0 && added < -80.0, "{added}");
}
