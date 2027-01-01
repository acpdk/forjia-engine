#![allow(clippy::disallowed_methods, reason = "these numbers are only compared")]

use std::sync::Arc;

use kira::info::MockInfoBuilder;
use kira::sound::SoundData;
use kira::sound::static_sound::StaticSoundData;

use super::*;

fn start(
    samples: impl IntoIterator<Item = f32>,
    side: f32,
) -> (Box<dyn Sound>, CommandWriter<f32>) {
    let frames: Arc<[Frame]> = samples.into_iter().map(Frame::from_mono).collect();
    let data = StaticSoundData {
        sample_rate: SOUND_RATE,
        frames,
        settings: Default::default(),
        slice: None,
    };
    let (head, moves) = Head::new(data.into_sound().unwrap().0, side * WIDEST_PAN);
    (Box::new(head), moves)
}

fn hear(sound: &mut dyn Sound, count: usize) -> Vec<Frame> {
    let mut frames = vec![Frame::ZERO; count];
    let info = MockInfoBuilder::new().build();
    for part in frames.chunks_mut(128) {
        sound.on_start_processing();
        sound.process(part, 1.0 / f64::from(SOUND_RATE), &info);
    }
    frames
}

fn wave(per_second: f32) -> impl Iterator<Item = f32> {
    let step = per_second * std::f32::consts::TAU / SOUND_RATE as f32;
    (0..4_800).map(move |index| (index as f32 * step).sin() * 0.5)
}

fn strength(frames: &[Frame], ear: impl Fn(&Frame) -> f32) -> f32 {
    frames[1_000..4_000].iter().map(|frame| ear(frame) * ear(frame)).sum::<f32>().sqrt()
}

#[test]
fn a_sound_from_the_front_does_not_change() {
    let (mut sound, _playing) = start(wave(700.0), 0.0);
    let heard = hear(&mut *sound, 5_000);
    for (index, wanted) in wave(700.0).enumerate() {
        assert_eq!(heard[index], Frame::from_mono(wanted), "frame {index}");
    }
    assert!(sound.finished());
}

#[test]
fn the_farther_ear_hears_later_and_only_high_tones_much_duller() {
    // A whole head at 343 metres per second: 0.0875 metres by 1 + a quarter turn.
    for (side, samples) in [(1.0, 31.5), (0.5, 12.5), (-1.0, 31.5)] {
        let (mut sound, _playing) = start([1.0], side);
        let heard = hear(&mut *sound, 200);
        let first = |ear: fn(&Frame) -> f32| heard.iter().position(|it| ear(it).abs() > 0.05);
        let (left, right) = (first(|it| it.left).unwrap(), first(|it| it.right).unwrap());
        let (near, far) = if side > 0.0 { (right, left) } else { (left, right) };
        assert_eq!(near, 0, "the sound itself is not later");
        assert!((far as f32 - samples).abs() <= 1.0, "{side}: {far}");
    }
    let difference = |per_second| {
        let (mut sound, _playing) = start(wave(per_second), 1.0);
        let heard = hear(&mut *sound, 4_800);
        20.0 * (strength(&heard, |it| it.right) / strength(&heard, |it| it.left)).log10()
    };
    let (low, high) = (difference(100.0), difference(8_000.0));
    assert!((0.0..1.0).contains(&low) && (12.0..25.0).contains(&high), "{low} {high}");
}

#[test]
fn a_sound_that_changes_side_does_not_click() {
    let (mut sound, mut playing) = start(wave(200.0), 1.0);
    let mut heard = hear(&mut *sound, 1_280);
    playing.write(-WIDEST_PAN);
    heard.extend(hear(&mut *sound, 3_400));
    let steps = heard.windows(2).skip(200);
    let largest = steps.map(|two| (two[1].left - two[0].left).abs()).fold(0.0, f32::max);
    assert!(largest < 0.03, "{largest}");
    let ends = &heard[4_000..];
    assert!(ends.iter().any(|it| (it.left - it.right).abs() > 0.05), "it is at the other side");
}

/// The same bits on every system, a browser included: `ci.sh web` runs it as WebAssembly.
#[test]
fn a_head_has_the_same_bits_everywhere() {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut ears = [-1.0, 1.0].map(|at| Ear::new(at, -0.9));
    for index in 0..20_000_usize {
        let sample = (index % 97) as f32 / 97.0 - 0.5;
        for ear in &mut ears {
            if index.is_multiple_of(16) {
                ear.turn((index / 16) as f32 / 625.0 - 1.0, 16);
            }
            hash = (hash ^ u64::from(ear.hear(sample).to_bits())).wrapping_mul(0x0100_0000_01b3);
        }
    }
    assert_eq!(format!("{hash:016x}"), "0867b18a15eef000");
}
