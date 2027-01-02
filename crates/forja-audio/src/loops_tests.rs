use assert_no_alloc::assert_no_alloc;
use forja_schema::{Fade, Projection, SOUND_RATE};
use kira::Frame;

use super::*;
use crate::{CHANNELS, Mixer, SoundBank, Voices, Volumes};

const FRONT: Camera = Camera {
    position: [0.0, 0.0, 10.0],
    target: [0.0; 3],
    projection: Projection::Orthographic { height: 10.0 },
};
const TICK: f32 = 0.01;
const TICK_SAMPLES: usize = 480 * CHANNELS;

/// A tone of `hertz` that lasts a second, so it repeats without a jump.
fn tone(hertz: f32, at: f32) -> LoopLayer {
    let step = hertz * std::f32::consts::TAU / SOUND_RATE as f32;
    let frames = (0..SOUND_RATE).map(|i| Frame::from_mono((i as f32 * step).sin() * 0.5));
    let data = StaticSoundData {
        sample_rate: SOUND_RATE,
        frames: frames.collect(),
        settings: Default::default(),
        slice: None,
    };
    LoopLayer { data: data.loop_region(..), at }
}

fn mixer(layers: Vec<LoopLayer>, fade: Option<Fade>) -> (Mixer, Voices) {
    let cue = LoopCue { layers, volume_db: 0.0, fade };
    let bank = SoundBank { loops: [("engine".to_string(), cue)].into(), ..SoundBank::default() };
    Mixer::new(bank, Volumes::default())
}

fn engine(entity: &str, strength: f32, value: f32) -> SoundLoop {
    SoundLoop { sound: "engine", entity: entity.to_string(), strength, value }
}

/// Plays one tick with these loops, all in the centre, and gives its left side.
fn tick(mixer: &mut Mixer, voices: &mut Voices, loops: &[SoundLoop]) -> Vec<f32> {
    mixer.set_loops(loops, |_| None, &FRONT, TICK);
    let mut samples = vec![0.0; TICK_SAMPLES];
    assert_no_alloc(|| voices.fill(&mut samples));
    samples.chunks(CHANNELS).map(|frame| frame[0]).collect()
}

fn ticks(mixer: &mut Mixer, voices: &mut Voices, loops: &[SoundLoop], count: usize) -> Vec<f32> {
    (0..count).flat_map(|_| tick(mixer, voices, loops)).collect()
}

/// How often the sound rises through zero.
fn waves(samples: &[f32]) -> usize {
    samples.windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count()
}

fn strength_of(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
}

fn largest_jump(samples: &[f32]) -> f32 {
    samples.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_loop_goes_on_without_a_gap_and_as_recorded() {
    let (mut mixer, mut voices) = mixer(vec![tone(100.0, 3_000.0)], None);
    let heard = ticks(&mut mixer, &mut voices, &[engine("car", 1.0, 3_000.0)], 250);
    let wanted = tone(100.0, 1.0).data.frames;
    for (index, sample) in heard.iter().enumerate().skip(960) {
        let wanted = wanted[index % SOUND_RATE as usize].left;
        assert!((sample - wanted).abs() < 1e-5, "frame {index}");
    }
    assert_eq!(mixer.loops_heard()["engine"], 250);
}

#[test]
fn the_value_changes_the_height_of_the_sound() {
    for (value, hertz) in [(1.0, 200), (2.0, 400), (0.5, 100), (0.0, 25), (1e9, 1_600)] {
        let (mut mixer, mut voices) = mixer(vec![tone(200.0, 1.0)], None);
        let heard = ticks(&mut mixer, &mut voices, &[engine("car", 1.0, value)], 100);
        assert!(waves(&heard).abs_diff(hertz) <= 1, "{value}: {}", waves(&heard));
    }
}

#[test]
fn two_recordings_of_different_heights_blend_evenly() {
    // Two heights that never coincide, so that their powers add up.
    for value in [100.0, 120.0, 150.0, 180.0, 200.0, 300.0] {
        let layers = vec![tone(300.0, 100.0), tone(1_000.0, 200.0)];
        let (mut mixer, mut voices) = mixer(layers, None);
        let heard = ticks(&mut mixer, &mut voices, &[engine("car", 1.0, value)], 100);
        let strength = strength_of(&heard[4_800..]);
        assert!((strength - 0.5 / 2.0_f32.sqrt()).abs() < 0.02, "{value}: {strength}");
    }
    let layers = [tone(1.0, 1.0), tone(1.0, 2.0), tone(1.0, 4.0)];
    let heard = |value| -> Vec<usize> {
        let loud = blend(&layers, value).filter(|(_, gain, _)| *gain > 0.001);
        loud.map(|(index, ..)| index).collect()
    };
    assert_eq!([heard(0.5), heard(1.0), heard(2.0), heard(9.0)], [[0], [0], [1], [2]]);
    assert_eq!([heard(1.5), heard(3.0)], [[0, 1], [1, 2]]);
}

#[test]
fn changes_starts_and_ends_do_not_click() {
    let (mut mixer, mut voices) = mixer(vec![tone(100.0, 1.0), tone(100.0, 2.0)], None);
    let mut heard = Vec::new();
    for step in 0..200_u16 {
        let turn = f32::from(step);
        let loops = [engine("car", (turn * 0.9).sin().abs(), 1.5 + (turn * 0.7).sin())];
        let is_there = step % 20 < 15;
        heard.extend(tick(&mut mixer, &mut voices, if is_there { &loops } else { &[] }));
    }
    // The steepest slope of the tone itself at its fastest is 0.02.
    assert!(largest_jump(&heard) < 0.04, "{}", largest_jump(&heard));
    ticks(&mut mixer, &mut voices, &[], 6);
    assert_eq!(strength_of(&tick(&mut mixer, &mut voices, &[])), 0.0, "it has ended");
}

#[test]
fn above_the_limit_the_loudest_are_heard() {
    let fade = Some(Fade { from: 1.0, to: 200.0 });
    let (mut mixer, mut voices) = mixer(vec![tone(100.0, 1.0)], fade);
    let mut samples = vec![0.0; TICK_SAMPLES];
    let names: Vec<String> = (0..500).map(|index| index.to_string()).collect();
    let loops: Vec<SoundLoop> = names.iter().map(|name| engine(name, 0.01, 1.0)).collect();
    // The listener is at another of them in every tick, so that all start and end all the time.
    for near in (0..500).step_by(131).cycle().take(200) {
        let position = |id: &str| Some([id.parse::<f32>().unwrap() - near as f32, 0.0, 0.0].into());
        mixer.set_loops(&loops, position, &FRONT, TICK);
        assert_no_alloc(|| voices.fill(&mut samples));
        let heard = &mixer.loops.playing;
        assert!(heard.len() <= MAX_LOOP_VOICES);
        assert!(mixer.loops.track.num_sounds() <= MAX_WITH_ENDING);
        assert!(
            heard.keys().all(|voice| position(&voice.entity).unwrap().position[0].abs() <= 100.0)
        );
    }
    assert!(mixer.most_loop_voices() > 200);
    let position = |id: &str| Some([id.parse::<f32>().unwrap() - 250.0, 0.0, 0.0].into());
    for _ in 0..10 {
        mixer.set_loops(&loops, position, &FRONT, TICK);
        voices.fill(&mut samples);
    }
    assert_eq!(mixer.loops.playing.len(), MAX_LOOP_VOICES);
    let nearest = |voice: &Voice| voice.entity == "250";
    assert!(mixer.loops.playing.keys().any(nearest));
}

#[test]
fn what_is_not_a_number_or_has_no_sound_is_not_heard() {
    let (mut mixer, mut voices) = mixer(vec![tone(100.0, 1.0)], None);
    let mut loops = vec![engine("a", f32::NAN, 1.0), engine("b", 1.0, f32::NAN)];
    loops.extend([engine("c", 0.0, 1.0), engine("d", -1.0, 1.0)]);
    loops.push(SoundLoop { sound: "wind", ..engine("e", 1.0, 1.0) });
    assert_eq!(strength_of(&ticks(&mut mixer, &mut voices, &loops, 10)), 0.0);
    assert_eq!((mixer.loops_heard()["engine"], mixer.most_loop_voices()), (0, 0));
    let too_strong = [engine("a", f32::INFINITY, f32::INFINITY), engine("a", 1.0, 1.0)];
    let heard = ticks(&mut mixer, &mut voices, &too_strong, 10);
    assert!(heard.iter().all(|sample| sample.abs() < 0.51));
}

#[test]
fn a_loop_has_its_side_its_volume_and_its_group() {
    let strengths = |volume_db, volumes, x| {
        let cue = LoopCue { layers: vec![tone(100.0, 1.0)], volume_db, fade: None };
        let loops = [("engine".to_string(), cue)].into();
        let (mut mixer, mut voices) =
            Mixer::new(SoundBank { loops, ..SoundBank::default() }, volumes);
        let mut sides = [Vec::new(), Vec::new()];
        for step in 0..20_u8 {
            // It starts in the centre and moves in the second half.
            let x = if step < 10 { 0.0 } else { x };
            mixer.set_loops(
                &[engine("car", 1.0, 1.0)],
                |_| Some([x, 0.0, 0.0].into()),
                &FRONT,
                TICK,
            );
            let mut samples = vec![0.0; TICK_SAMPLES];
            voices.fill(&mut samples);
            for (side, first) in sides.iter_mut().zip(0..) {
                side.extend(samples.iter().skip(first).step_by(CHANNELS));
            }
        }
        sides.map(|side: Vec<f32>| strength_of(&side[12 * 480..]))
    };
    let full = Volumes::default();
    let [left, right] = strengths(0.0, full, 8.0);
    assert!(right > 1.5 * left && left > 0.0, "{left} {right}");
    let [centre, _] = strengths(0.0, full, 0.0);
    let [quiet, _] = strengths(-20.0, full, 0.0);
    assert!((quiet * 10.0 - centre).abs() < 1e-3);
    assert_eq!(strengths(0.0, Volumes { effects: 0.0, ..full }, 0.0), [0.0; 2]);
    assert_eq!(strengths(0.0, Volumes { music: 0.0, ..full }, 0.0), [centre; 2]);
}

#[test]
fn equal_loops_do_not_go_in_step_and_a_repeated_one_counts_once() {
    let start = |started| start_of(&tone(100.0, 1.0).data, started);
    assert_eq!(start(0), 0);
    assert_ne!(start(1), start(2));
    let layers = || vec![tone(100.0, 1.0), tone(130.0, 2.0)];
    let twice = [engine("car", 0.0, 1.0), engine("car", 1.0, 2.0)];
    let (mut mixer, mut voices) = mixer(layers(), None);
    assert_eq!(strength_of(&ticks(&mut mixer, &mut voices, &twice, 5)), 0.0);
}

#[test]
fn another_speed_adds_no_tones() {
    // 10 kHz played a quarter faster is 12.5 kHz: 480 samples have whole waves of both.
    let (mut mixer, mut voices) = mixer(vec![tone(10_000.0, 1.0)], None);
    let heard = ticks(&mut mixer, &mut voices, &[engine("car", 1.0, 1.25)], 60);
    let step = 12_500.0 * std::f64::consts::TAU / f64::from(SOUND_RATE);
    let heard = &heard[4_800..];
    let (mut sine, mut cosine, mut whole) = (0.0, 0.0, 0.0);
    for (index, sample) in heard.iter().enumerate() {
        let (angle, sample) = (index as f64 * step, f64::from(*sample));
        (sine, cosine) = (sine + sample * angle.sin(), cosine + sample * angle.cos());
        whole += sample * sample;
    }
    let tone = 2.0 * (sine * sine + cosine * cosine) / heard.len() as f64;
    assert!((whole - tone) / tone < 1e-5, "{} {}", whole, tone);
}
