use assert_no_alloc::assert_no_alloc;

use super::*;
use crate::{CHANNELS, Mixer, SoundBank, Voices, Volumes};

const RATE: usize = SOUND_RATE as usize;
/// Frames in 10 ms.
const TICK: usize = RATE / 100;

/// The track that `json` describes, whose files `load` gives by their names.
pub(crate) fn track(json: &str, load: impl Fn(&str) -> StaticSoundData) -> Track {
    let music: Music = serde_json::from_str(json).unwrap();
    Track::new("", &music, &mut |_, file| Some(load(file))).unwrap()
}

/// A sound of a second whose name is its waves per second, or `steady`, which is 0.25 all the time.
fn sound(name: &str) -> StaticSoundData {
    let hertz: Option<f32> = name.parse().ok();
    let sample = |index: u32| {
        let turn = index as f32 / SOUND_RATE as f32 * std::f32::consts::TAU;
        hertz.map_or(0.25, |hertz| (turn * hertz).sin() * 0.25)
    };
    StaticSoundData {
        sample_rate: SOUND_RATE,
        frames: (0..SOUND_RATE).map(|index| Frame::from_mono(sample(index))).collect(),
        settings: Default::default(),
        slice: None,
    }
}

fn mixer(tracks: &[(&str, &str)]) -> (Mixer, Voices) {
    let music = tracks.iter().map(|(name, json)| (name.to_string(), track(json, sound)));
    let bank = SoundBank { music: music.collect(), ..SoundBank::default() };
    Mixer::new(bank, Volumes::default())
}

fn cue(track: &'static str, tension: f32) -> Option<MusicCue> {
    Some(MusicCue { track, tension })
}

/// The left side of so many ticks with this music.
fn hear(both: &mut (Mixer, Voices), cue: Option<MusicCue>, ticks: usize) -> Vec<f32> {
    let mut heard = Vec::new();
    let mut samples = vec![0.0; TICK * CHANNELS];
    for _ in 0..ticks {
        both.0.set_music(cue);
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

fn is_near(heard: &[f32], wanted: impl Fn(usize) -> f32) -> bool {
    heard.iter().enumerate().all(|(index, sample)| (sample - wanted(index)).abs() < 1e-5)
}

#[test]
fn a_track_replaces_another_evenly_in_its_time() {
    let mut both =
        mixer(&[("music", r#"{"file": "300"}"#), ("battle", r#"{"file": "500", "fade_s": 0.5}"#)]);
    let before = hear(&mut both, cue("music", 0.0), 30);
    let change = hear(&mut both, cue("battle", 0.0), 50);
    // In 0.05 seconds both have whole waves.
    for part in change.chunks(TICK * 5) {
        assert!((power(part) / power(&before) - 1.0).abs() < 0.03, "{}", power(part));
    }
    let after = hear(&mut both, cue("battle", 0.0), 130);
    let wanted = sound("500").frames;
    assert!(is_near(&after, |index| wanted[(RATE / 2 + index) % RATE].left));
    let all = [before, change, after].concat();
    // The steepest slope of 500 waves is 0.0164.
    assert!(largest_jump(&all) < 0.03, "{}", largest_jump(&all));
}

#[test]
fn a_track_starts_again_unless_it_resumes() {
    for (resumes, start) in [(false, 0), (true, 60)] {
        let battle = format!(r#"{{"file": "2", "fade_s": 0.1, "resumes": {resumes}}}"#);
        let mut both = mixer(&[("battle", &battle)]);
        hear(&mut both, cue("battle", 0.0), 50);
        hear(&mut both, None, 40);
        assert_eq!(power(&hear(&mut both, None, 5)), 0.0, "it has ended");
        hear(&mut both, cue("battle", 0.0), 11);
        let heard = hear(&mut both, cue("battle", 0.0), 20);
        let wanted = sound("2").frames;
        let slack = 0.25 * 4.0 * std::f32::consts::PI * 0.01;
        let first = wanted[(start + 11) * TICK].left;
        assert!((heard[0] - first).abs() < slack, "{resumes}: {} {first}", heard[0]);
    }
}

#[test]
fn layers_follow_the_tension_and_never_lose_the_step() {
    let battle = r#"{"file": "100", "layers": [{"file": "300", "from": 0.2, "to": 0.6},
        {"file": "700", "from": 0.5, "to": 0}]}"#;
    let mut both = mixer(&[("battle", battle)]);
    let [low, middle, high] = ["100", "300", "700"].map(|name| sound(name).frames);
    let calm = hear(&mut both, cue("battle", 0.0), 110);
    let wanted = |index: usize| low[index % RATE].left + high[index % RATE].left;
    assert!(is_near(&calm, wanted));
    let change = hear(&mut both, cue("battle", 1.0), 110);
    assert!(largest_jump(&[calm, change].concat()) < 0.05);
    let tense = hear(&mut both, cue("battle", 9.0), 250);
    let start = 220 * TICK;
    let wanted = |index: usize| low[index % RATE].left + middle[index % RATE].left;
    assert!(is_near(&tense, |index| wanted(start + index)));
    hear(&mut both, cue("battle", f32::NAN), 110);
    let asked = both.0.music_asked();
    let asked = ["battle", "battle.layers[0]", "battle.layers[1]"].map(|name| asked[name]);
    assert_eq!(asked[1], 360);
    assert_eq!(asked[0], 580);
}

#[test]
fn the_first_music_is_heard_at_once_and_an_unknown_one_is_silent() {
    let tracks = [("music", r#"{"file": "100"}"#), ("calm", r#"{"file": "steady"}"#)];
    let heard = hear(&mut mixer(&tracks), cue("calm", 0.0), 10);
    assert!(is_near(&heard, |_| 0.25), "{}", heard[0]);
    assert_eq!(power(&hear(&mut mixer(&tracks), None, 10)), 0.0);
    // The speakers may already sound when the rules say it.
    let mut both = mixer(&tracks);
    let mut samples = [0.0; TICK * CHANNELS];
    both.1.fill(&mut samples);
    assert!(is_near(&hear(&mut both, cue("calm", 0.0), 10)[TICK..], |_| 0.25));
    let mut both = mixer(&tracks);
    assert!(power(&hear(&mut both, cue("music", 0.0), 10)) > 0.01);
    hear(&mut both, cue("boss", 0.0), 201);
    assert_eq!(power(&hear(&mut both, cue("boss", 0.0), 10)), 0.0);
}

#[test]
fn changing_all_the_time_does_not_click() {
    let mut both = mixer(&[
        ("music", r#"{"file": "100", "fade_s": 0.3}"#),
        ("calm", r#"{"file": "50", "fade_s": 0}"#),
        ("battle", r#"{"file": "80", "resumes": true, "layers": [{"file": "30", "from": 0}]}"#),
    ]);
    let mut heard = Vec::new();
    for step in 0..400_u16 {
        let track = ["music", "battle", "calm", "battle", "unknown"][usize::from(step / 3 % 5)];
        let tension = f32::from(step % 7) / 6.0;
        heard.extend(hear(&mut both, cue(track, tension), usize::from(step % 4)));
    }
    // A change of 10 ms adds at most 0.25 * PI / 2 / 480 = 0.0008 for each to slopes of 0.003.
    assert!(largest_jump(&heard) < 0.02, "{}", largest_jump(&heard));
}
