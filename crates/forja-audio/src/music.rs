//! The music: any number of tracks at once, each with a volume that changes little by little.
//!
//! One sound of Kira plays them all, so that those that start in the same tick are always in step.

use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::Arc;

use forja_schema::{MAX_TRACKS, MusicTrack, SOUND_RATE};
use kira::Frame;
use kira::command::{CommandReader, CommandWriter, command_writer_and_reader};
use kira::info::Info;
use kira::sound::{Sound, SoundData};

use crate::ahead::{AHEAD, Coming};

/// Quicker than this, a change would click.
const SHORTEST_CHANGE: f32 = 0.01;
const LONGEST_CHANGE: f32 = 3_600.0;

/// A recording and its strength.
pub(crate) type Recorded = (Arc<[Frame]>, f32);

/// The volume of each track and the seconds to reach it; nothing for those that are not given.
type Wishes = [Option<(f32, f32)>; MAX_TRACKS + 1];

/// The side of the game.
pub(crate) struct Music {
    names: Vec<String>,
    wishes: CommandWriter<Wishes>,
}

impl Music {
    /// `volume` is the strength of the whole group.
    pub(crate) fn new(
        tracks: BTreeMap<String, Recorded>,
        coming: Coming,
        volume: f32,
    ) -> (Self, Players) {
        let (wishes, asked) = command_writer_and_reader();
        let names = tracks.keys().cloned().collect();
        let players = tracks.into_values().map(|(frames, strength)| Player {
            frames,
            strength,
            at: 0,
            is_known: false,
            power: 0.0,
            wish: None,
            wanted: 0.0,
            step: 0.0,
        });
        (Self { names, wishes }, Players { tracks: players.collect(), asked, coming, volume })
    }

    pub(crate) fn set(&mut self, tracks: &[MusicTrack<'_>]) {
        let mut wishes = [None; MAX_TRACKS + 1];
        for (wish, name) in wishes.iter_mut().zip(&self.names) {
            let given = tracks.iter().find(|each| each.track == name);
            // `max` makes 0 of what is not a number.
            *wish = given.map(|it| (it.volume.max(0.0).clamp(0.0, 1.0), it.seconds.max(0.0)));
        }
        self.wishes.write(wishes);
    }
}

/// Counts a tick for each of `tracks` that has a recording.
pub(crate) fn count(heard: &mut BTreeMap<String, u64>, tracks: &[MusicTrack<'_>]) {
    for (name, ticks) in heard {
        let is_heard = tracks.iter().find(|it| it.track == name).is_some_and(|it| it.volume > 0.0);
        *ticks = ticks.saturating_add(u64::from(is_heard));
    }
}

/// The side of the speakers.
pub(crate) struct Players {
    tracks: Vec<Player>,
    asked: CommandReader<Wishes>,
    coming: Coming,
    volume: f32,
}

struct Player {
    frames: Arc<[Frame]>,
    strength: f32,
    /// The next frame to play.
    at: usize,
    /// Whether the mix was told what comes.
    is_known: bool,
    /// The square of its volume. It is what goes evenly from one value to another, so that a track that
    /// replaces another in the same time leaves no hole between them.
    power: f32,
    wish: Option<(f32, f32)>,
    /// The power to reach, and how much of the way is made in one frame.
    wanted: f32,
    step: f32,
}

impl Player {
    fn ask(&mut self, wish: Option<(f32, f32)>) {
        let (volume, seconds) = wish.unwrap_or((0.0, self.wish.map_or(0.0, |(_, last)| last)));
        let is_new = self.wish.is_none();
        self.wish = wish;
        let wanted = volume * volume;
        if wanted == self.wanted {
            return;
        }
        self.wanted = wanted;
        // A track that starts at once is heard as recorded from its first frame.
        if is_new && self.power == 0.0 && seconds == 0.0 {
            self.power = self.wanted;
        }
        let frames = seconds.clamp(SHORTEST_CHANGE, LONGEST_CHANGE) * SOUND_RATE as f32;
        self.step = (self.wanted - self.power).abs() / frames;
    }

    fn add_to(&mut self, out: &mut [Frame]) {
        if self.wish.is_none() && self.power == 0.0 {
            (self.at, self.is_known) = (0, false);
            return;
        }
        let from = self.power.sqrt() * self.strength;
        let most = self.step * out.len() as f32;
        self.power += (self.wanted - self.power).clamp(-most, most);
        let slope = (self.power.sqrt() * self.strength - from) / out.len() as f32;
        let rest = self.frames.get(self.at..).unwrap_or_default();
        let frames = rest.iter().chain(self.frames.iter().cycle());
        for (index, (out, frame)) in out.iter_mut().zip(frames).enumerate() {
            let gain = from + slope * index as f32;
            out.left += frame.left * gain;
            out.right += frame.right * gain;
        }
        let next = self.at.saturating_add(out.len());
        self.at = next.checked_rem(self.frames.len()).unwrap_or(0);
    }

    /// Tells the mix the `samples` that it does not know yet, as if the volume stayed as it is: in so
    /// little time it hardly changes. Call it after [`Self::add_to`].
    fn say_what_comes(&mut self, coming: &Coming, volume: f32, samples: usize) {
        if self.wish.is_none() && self.power == 0.0 {
            return;
        }
        let from = if self.is_known { AHEAD } else { samples };
        let gain = self.power.sqrt() * self.strength * volume;
        let start = self.at.saturating_add(from.saturating_sub(samples));
        let start = start.checked_rem(self.frames.len()).unwrap_or(0);
        let rest = self.frames.get(start..).unwrap_or_default();
        let frames = rest.iter().chain(self.frames.iter().cycle());
        let count = AHEAD.saturating_add(samples).saturating_sub(from);
        coming.add(from, frames.take(count).map(|it| Frame::new(it.left * gain, it.right * gain)));
        self.is_known = true;
    }
}

impl Sound for Players {
    fn process(&mut self, out: &mut [Frame], _: f64, _: &Info<'_>) {
        out.fill(Frame::ZERO);
        if let Some(wishes) = self.asked.read() {
            self.tracks.iter_mut().zip(wishes).for_each(|(track, wish)| track.ask(wish));
        }
        for track in &mut self.tracks {
            track.add_to(out);
            track.say_what_comes(&self.coming, self.volume, out.len());
        }
    }

    fn finished(&self) -> bool {
        false
    }
}

impl SoundData for Players {
    type Error = Infallible;
    type Handle = ();

    fn into_sound(self) -> Result<(Box<dyn Sound>, ()), Infallible> {
        Ok((Box::new(self), ()))
    }
}

#[cfg(test)]
#[path = "music_tests.rs"]
mod tests;
