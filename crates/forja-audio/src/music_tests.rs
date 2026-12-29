use assert_no_alloc::assert_no_alloc;

use super::*;
use crate::{CHANNELS, Mixer, SoundBank, Voices, Volumes};

const RATE: usize = SOUND_RATE as usize;
/// Frames in 10 ms.
const TICK: usize = RATE / 100;
const NAMES: [&str; 3] = ["100", "300", "500"];

/// A second of so many waves.
fn wave(hertz: &str) -> Arc<[Frame]> {
    let step = hertz.parse::<f32>().unwrap() * std::f32::consts::TAU / SOUND_RATE as f32;
    (0..RATE).map(|index| Frame::from_mono((index as f32 * step).sin() * 0.25)).collect()
}

fn mixer() -> (Mixer, Voices) {
    let music = NAMES.map(|name| (name.to_string(), (wave(name), 1.0))).into();
    Mixer::new(SoundBank { music, ..SoundBank::default() }, Volumes::default())
}

fn track(track: &str, volume: f32, seconds: f32) -> MusicTrack<'_> {
    MusicTrack { track, volume, seconds }
}

/// The left side of so many ticks with these tracks.
fn hear(both: &mut (Mixer, Voices), tracks: &[MusicTrack<'_>], ticks: usize) -> Vec<f32> {
    let mut heard = Vec::new();
    let mut samples = vec![0.0; TICK * CHANNELS];
    for _ in 0..ticks {
        both.0.set_music(tracks);
        assert_no_alloc(|| both.1.fill(&mut samples));
        heard.extend(samples.chunks(CHANNELS).map(|frame| frame[0]));
    }
    heard
}

fn power(samples: &[f32]) -> f32 {
    samples.iter().map(|it| it * it).sum::<f32>() / samples.len() as f32
}

fn largest_jump(samples: &[f32]) -> f32 {
    samples.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max)
}

/// Whether these are the tracks with their volumes, all from this frame on.
fn is_mix(heard: &[f32], tracks: &[(&str, f32)], start: usize) -> bool {
    let waves: Vec<_> = tracks.iter().map(|(name, volume)| (wave(name), volume)).collect();
    heard.iter().zip(start..).all(|(sample, at)| {
        let at = at % RATE;
        let wanted: f32 = waves.iter().map(|(wave, volume)| wave[at].left * *volume).sum();
        (sample - wanted).abs() < 1e-5
    })
}

#[test]
fn a_track_replaces_another_without_a_hole_or_a_click() {
    let mut both = mixer();
    let before = hear(&mut both, &[track("300", 1.0, 0.0)], 30);
    assert!(is_mix(&before, &[("300", 1.0)], 0), "it starts as recorded");
    let next = [track("300", 0.0, 0.5), track("500", 1.0, 0.5)];
    let change = hear(&mut both, &next, 50);
    // In 0.05 seconds both have whole waves.
    for part in change.chunks(TICK * 5) {
        assert!((power(part) / power(&before) - 1.0).abs() < 0.03, "{}", power(part));
    }
    let after = hear(&mut both, &next[1..], 130);
    assert!(is_mix(&after[TICK..], &[("500", 1.0)], 51 * TICK));
    // The steepest slope of 500 waves is 0.0164.
    assert!(largest_jump(&[before, change, after].concat()) < 0.03);
}

#[test]
fn tracks_that_start_together_stay_in_step_also_in_silence() {
    let mut both = mixer();
    hear(&mut both, &[track("100", 1.0, 0.0), track("300", 0.0, 0.0)], 250);
    hear(&mut both, &[track("100", 1.0, 0.0), track("300", 0.5, 0.2)], 21);
    let heard = hear(&mut both, &[track("100", 1.0, 0.0), track("300", 0.5, 0.2)], 200);
    assert!(is_mix(&heard, &[("100", 1.0), ("300", 0.5)], 271 * TICK));
    assert_eq!((both.0.music_heard()["100"], both.0.music_heard()["300"]), (471, 221));
}

#[test]
fn a_track_that_is_no_longer_given_fades_out_and_starts_again() {
    let mut both = mixer();
    hear(&mut both, &[track("100", 1.0, 0.3)], 40);
    assert!(power(&hear(&mut both, &[], 25)) > 0.001);
    hear(&mut both, &[], 6);
    assert_eq!(power(&hear(&mut both, &[], 5)), 0.0);
    assert!(is_mix(&hear(&mut both, &[track("100", 1.0, 0.0)], 5), &[("100", 1.0)], 0));
}

#[test]
fn any_change_at_any_moment_does_not_click() {
    let mut both = mixer();
    let mut heard = Vec::new();
    for step in 0..400_u16 {
        let volume = |turn: u16| f32::from((step * turn) % 7) / 6.0;
        let seconds = f32::from(step % 3) / 10.0;
        let all = [track("100", volume(3), seconds), track("300", volume(5), 0.0)];
        // Both start and end again and again, the second one from the start of its wave.
        heard.extend(hear(&mut both, &all[..usize::from(step / 5 % 3)], usize::from(step % 4)));
    }
    assert!(largest_jump(&heard) < 0.03, "{}", largest_jump(&heard));
}

#[test]
fn what_is_not_a_number_or_has_no_recording_is_not_heard() {
    let mut both = mixer();
    let odd = [track("100", f32::NAN, f32::NAN), track("boss", 1.0, 0.0), track("300", -1.0, 0.0)];
    assert_eq!(power(&hear(&mut both, &odd, 5)), 0.0);
    let loud = [track("100", 9.0, -1.0), track("100", 0.0, 0.0)];
    assert!(is_mix(&hear(&mut mixer(), &loud, 5), &[("100", 1.0)], 0));
    hear(&mut both, &[track("300", 1.0, f32::INFINITY)], 5);
    assert_eq!(both.0.music_heard().keys().collect::<Vec<_>>(), NAMES);
}
