//! What an ear would notice in what `listen` saves, for an agent that has none. Each part of the mix is
//! also made alone, to know which one covers which.

use std::collections::BTreeMap;

use forja_audio::{
    BandLevels, CHANNELS, MaskedEvent, Mixer, Part, SoundBank, Voices, Volumes, loudness,
    masked_events,
};
use forja_core::World;
use forja_schema::{Diagnostic, MusicTrack, SOUND_RATE, SoundLoop};
use serde::Serialize;
use serde_json::{Value, json};

use crate::sound::{play_new_events, set_loops};

/// Most samples made at once.
const BLOCK: usize = 512;

/// A part of the mix, made alone.
struct Alone {
    mixer: Mixer,
    voices: Voices,
    bands: BandLevels,
}

impl Alone {
    /// Silent for the `frames` before now.
    fn new(bank: SoundBank, for_headphones: bool, frames: usize) -> Self {
        let (mut mixer, voices) = Mixer::new(bank, Volumes::default());
        if for_headphones {
            mixer.use_headphones();
        }
        Self { mixer, voices, bands: BandLevels::after(frames) }
    }

    fn hear(&mut self, samples: usize) {
        let mut left = samples;
        while left > 0 {
            let mut block = [0.0; BLOCK];
            let part = left.min(BLOCK);
            if let Some(block) = block.get_mut(..part) {
                self.voices.fill(block);
                self.bands.hear(block);
            }
            left = left.saturating_sub(part);
        }
    }
}

/// Every part of the mix of a game, beside the whole.
pub(crate) struct Parts {
    bank: SoundBank,
    for_headphones: bool,
    music: Alone,
    loops: Alone,
    /// Each kind of event with a sound, from the first time it happens.
    events: BTreeMap<String, Alone>,
    /// The frames where each kind happened.
    starts: BTreeMap<String, Vec<usize>>,
    frames: usize,
}

impl Parts {
    pub(crate) fn new(bank: SoundBank, for_headphones: bool) -> Self {
        let alone = |part| Alone::new(bank.alone(part), for_headphones, 0);
        let (music, loops) = (alone(Part::Music), alone(Part::Loops));
        let (events, starts) = (BTreeMap::new(), BTreeMap::new());
        Self { bank, for_headphones, music, loops, events, starts, frames: 0 }
    }

    /// Goes on for as many samples as the whole mix.
    pub(crate) fn hear(&mut self, samples: usize) {
        let events = self.events.values_mut();
        events.chain([&mut self.music, &mut self.loops]).for_each(|part| part.hear(samples));
        self.frames = self.frames.saturating_add(samples / CHANNELS);
    }

    /// Plays the sounds of a tick, as the whole mix does.
    pub(crate) fn play<S: Serialize>(
        &mut self,
        world: &World<S>,
        music: &[MusicTrack<'_>],
        loops: &[SoundLoop],
        tick_seconds: f32,
    ) {
        for event in world.new_events().filter(|event| self.bank.has_event(event.kind)) {
            let new = || {
                let bank = self.bank.alone(Part::Event(event.kind));
                Alone::new(bank, self.for_headphones, self.frames)
            };
            self.events.entry(event.kind.to_string()).or_insert_with(new);
            self.starts.entry(event.kind.to_string()).or_default().push(self.frames);
        }
        for part in self.events.values_mut().chain([&mut self.music, &mut self.loops]) {
            play_new_events(&mut part.mixer, world);
            part.mixer.set_music(music);
            set_loops(&mut part.mixer, loops, world, tick_seconds);
        }
    }

    /// What there is to know about the whole mix, `samples`, and what to change. `tick_of` tells when a
    /// frame is heard.
    pub(crate) fn describe(
        self,
        samples: &[f32],
        tick_of: impl Fn(usize) -> u64,
    ) -> (Value, Vec<String>) {
        let events = self.events.into_iter().map(|(kind, part)| (kind, part.bands));
        let events: BTreeMap<String, BandLevels> = events.collect();
        let rest = [("the music", &self.music.bands), ("the loops", &self.loops.bands)];
        let masked = masked_events(&events, &rest, &self.starts);
        let flaws = self.bank.flaws();
        let loudness = loudness(samples);
        let described = json!({
            "integrated_loudness_lufs": loudness.map(|it| it.integrated),
            "max_momentary_loudness_lufs": loudness.map(|it| it.max_momentary),
            "true_peak_db": loudness.map(|it| it.true_peak_db),
            "masked_events": masked.iter().map(|it| json!({
                "event": it.kind,
                "times": it.times,
                "total": it.total,
                "first_tick": tick_of(it.first),
                "masked_by": it.masked_by,
                "needed_boost_db": it.needed_boost_db,
            })).collect::<Vec<_>>(),
            "file_issues": flaws,
        });
        let masked = masked.iter().map(|it| told(it, tick_of(it.first)));
        let flaws = flaws
            .iter()
            .map(|Diagnostic { path, message, fix, .. }| format!("{path}: {message}. {fix}"));
        (described, masked.chain(flaws).collect())
    }
}

fn told(it: &MaskedEvent, tick: u64) -> String {
    let MaskedEvent { kind, times, total, masked_by, needed_boost_db, .. } = it;
    let Some(boost_db) = needed_boost_db else {
        return format!(
            "`{kind}` makes almost no sound {times} of {total} time(s), first at tick {tick}"
        );
    };
    let by = masked_by.as_deref().unwrap_or("the others");
    format!(
        "nobody notices `{kind}` {times} of {total} time(s), first at tick {tick}, because of {by}: it needs \
         about {boost_db:.0} decibels more, or {by} as much less; `music_ducking_db` makes the music do it"
    )
}

/// The frame of the mix, as a number of ticks after the first.
pub(crate) fn ticks_in(frame: usize, ticks_per_second: u32) -> u64 {
    let ticks = (frame as u64).saturating_mul(ticks_per_second.into());
    ticks.checked_div(SOUND_RATE.into()).unwrap_or(0)
}
