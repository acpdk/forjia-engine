use std::collections::BTreeSet;
use std::path::Path;

use forja_audio::{CHANNELS, Mixer};
use forja_core::{Game, Replay};
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::files::{check_output_path, read_sounds, write_wav};
use crate::sound::{describe_mix, play_new_events, warn_of_dropped};

/// Samples per second without speakers; most devices use it.
pub(crate) const OFFLINE_RATE: u32 = 48_000;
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
    let (scene, inputs) = files.read(game)?;
    if inputs.ticks > MAX_SECONDS.saturating_mul(G::TICKS_PER_SECOND.into()) {
        let summary = format!("the input log lasts more than {MAX_SECONDS} seconds");
        return Err(Envelope::bad_input(summary, Value::Null)
            .with_next("Use a shorter input log that has the sounds to check."));
    }
    let (mut mixer, mut voices) = Mixer::new(read_sounds(sounds, OFFLINE_RATE)?);
    let mut replay = Replay::new(game, &scene, &inputs);
    let mut samples = Vec::new();
    let mut silent_events = BTreeSet::new();
    let mut fill_until = |samples: &mut Vec<f32>, tick: u64| {
        let filled = samples.len();
        samples.resize(samples_at(tick, G::TICKS_PER_SECOND), 0.0);
        if let Some(new) = samples.get_mut(filled..) {
            voices.fill(new);
        }
    };
    while replay.step() {
        let world = replay.world();
        fill_until(&mut samples, world.tick());
        play_new_events(&mut mixer, world);
        let kinds = world.new_events().map(|event| event.kind);
        silent_events.extend(kinds.filter(|kind| !mixer.played().contains_key(*kind)));
    }
    let tail = SECONDS_AFTER_THE_END.saturating_mul(G::TICKS_PER_SECOND.into());
    fill_until(&mut samples, replay.world().tick().saturating_add(tail));
    write_wav(out, OFFLINE_RATE, &samples)?;

    let peak = samples.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    let seconds = samples.len() as f64 / CHANNELS as f64 / f64::from(OFFLINE_RATE);
    let data = json!({
        "file": out.display().to_string(),
        "seconds": seconds,
        "rate": OFFLINE_RATE,
        "peak_db": decibels(peak).max(LOWEST_PEAK_DB),
        "mix": describe_mix(&mixer),
        "events_without_sound": silent_events,
    });
    let envelope = Envelope::success(format!("Saved {seconds:.1} seconds of sound"), data);
    Ok(warnings(&mixer, peak).into_iter().fold(envelope, Envelope::with_warning))
}

/// Samples of both channels from the start of the game to the end of `tick`.
fn samples_at(tick: u64, ticks_per_second: u32) -> usize {
    let frames = tick.saturating_mul(OFFLINE_RATE.into()).checked_div(ticks_per_second.into());
    usize::try_from(frames.unwrap_or(0)).unwrap_or(usize::MAX).saturating_mul(CHANNELS)
}

fn warnings(mixer: &Mixer, peak: f32) -> Vec<String> {
    let never = mixer.played().iter().filter(|(_, times)| **times == 0);
    let never: Vec<&str> = never.map(|(kind, _)| kind.as_str()).collect();
    let mut found = Vec::new();
    if !never.is_empty() {
        found.push(format!("these events have a sound and did not happen: {}", never.join(", ")));
    }
    if peak == 0.0 {
        found.push("nothing is heard".to_string());
    }
    found.extend(warn_of_dropped(mixer));
    found
}

#[allow(clippy::disallowed_methods, reason = "a number for the reader, not for the game")]
fn decibels(strength: f32) -> f32 {
    20.0 * strength.log10()
}
