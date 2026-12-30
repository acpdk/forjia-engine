use kira::sound::static_sound::StaticSoundData;

use super::*;

fn tone(per_second: f32, strength: f32, seconds: f32) -> Vec<f32> {
    let step = per_second * std::f32::consts::TAU / SOUND_RATE as f32;
    let frames = 0..(seconds * SOUND_RATE as f32) as usize;
    frames.flat_map(|i| [(i as f32 * step).sin() * strength; 2]).collect()
}

fn bands(samples: &[f32]) -> BandLevels {
    let mut bands = BandLevels::default();
    samples.chunks(256).for_each(|part| bands.hear(part));
    bands
}

#[test]
fn a_mix_is_as_loud_as_a_studio_would_measure() {
    // The standard says that this tone in both sides, 23 decibels under the most, is -23 LUFS.
    let tone = tone(997.0, 10.0_f32.powf(-23.0 / 20.0), 5.0);
    let loudness = loudness(&tone).unwrap();
    assert!((loudness.integrated + 23.0).abs() < 0.1, "{loudness:?}");
    assert!(
        (loudness.max_momentary + 23.0).abs() < 0.1 && (loudness.true_peak_db + 23.0).abs() < 0.1
    );
    assert_eq!(super::loudness(&[0.0; 96_000]), None);
    // A quarter of the rate, sampled 45 degrees before each top: 3 decibels are between the samples.
    let occlusion: Vec<f32> =
        [0.5, 0.5, -0.5, -0.5].repeat(24_000).iter().flat_map(|x| [*x; 2]).collect();
    let peak = super::loudness(&occlusion).unwrap().true_peak_db;
    assert!((peak + 3.01).abs() < 0.3, "{peak}");
}

#[test]
fn a_sound_is_covered_by_a_louder_one_in_its_tones() {
    let music = bands(&tone(500.0, 0.3, 1.0));
    let margin = |per_second, strength| {
        let own = bands(&tone(per_second, strength, 1.0));
        BandLevels::is_masked(own.margin(&[&music], 9_600))
    };
    assert!(margin(500.0, 0.05), "under the same tone");
    assert!(!margin(500.0, 0.3), "as loud");
    assert!(!margin(4_000.0, 0.02), "in tones that are free");
    assert!(margin(4_000.0, 0.000_1), "too faint by itself");
}

#[test]
fn what_is_covered_says_when_and_how_much_is_missing() {
    let parts = [("coin".to_string(), bands(&tone(500.0, 0.03, 2.0)))].into();
    let music = bands(&tone(500.0, 0.3, 1.0));
    let starts = [("coin".to_string(), vec![4_800, 72_000])].into();
    let found = masked_events(&parts, &[("music", &music)], &starts);
    assert_eq!((found[0].times, found[0].total, found[0].first), (1, 2, 4_800));
    assert_eq!(found[0].masked_by.as_deref(), Some("music"));
    // It is 20 decibels under it, 15 more than what is still noticed, and 3 to be sure.
    assert!((found[0].needed_boost_db.unwrap() - 18.0).abs() < 1.0, "{found:?}");
}

#[test]
fn a_bad_recording_is_told_with_its_place() {
    let data = |samples: Vec<f32>| StaticSoundData {
        sample_rate: SOUND_RATE,
        frames: samples.into_iter().map(Frame::from_mono).collect(),
        settings: Default::default(),
        slice: None,
    };
    // 100 waves per second: 4,800 samples are ten whole waves.
    let wave = |from: usize, to: usize, strength: f32| -> Vec<f32> {
        let sample = |i: usize| (i as f32 * std::f32::consts::TAU / 480.0).sin() * strength;
        (from..to).map(sample).collect()
    };
    let music = |to: usize| [("music".to_string(), (data(wave(0, to, 0.8)).frames, 1.0))].into();
    let good = wave(0, 4_801, 0.8);
    let late = [vec![0.0; 960], good.clone()].concat();
    let abrupt = wave(0, 4_700, 0.8);
    let cut_off = wave(0, 9_601, 1.5).iter().map(|it| it.clamp(-1.0, 1.0)).collect();
    let variants = [good, late, abrupt, cut_off].map(data).into();
    let cues = [("hit".to_string(), Cue { variants, volume_db: 0.0, fade: None })].into();
    let bank = SoundBank { cues, music: music(4_700), ..SoundBank::default() };
    let found: Vec<_> = bank.flaws().into_iter().map(|it| (it.code, it.path)).collect();
    let place = |index: usize| format!("events.hit.files[{index}]");
    assert_eq!(
        found,
        [
            ("leading_silence", place(1)),
            ("abrupt_end", place(2)),
            ("clipping", place(3)),
            ("loop_discontinuity", "music.file".to_string()),
        ]
    );
    let good = SoundBank { music: music(4_800), ..SoundBank::default() };
    assert_eq!(good.flaws(), []);
}
