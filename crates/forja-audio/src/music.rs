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
    pub(crate) fn new(tracks: BTreeMap<String, Recorded>) -> (Self, Players) {
        let (wishes, asked) = command_writer_and_reader();
        let names = tracks.keys().cloned().collect();
        let players = tracks.into_values().map(|(frames, strength)| Player {
            frames,
            strength,
            at: 0,
            power: 0.0,
            wish: None,
            wanted: 0.0,
            step: 0.0,
        });
        (Self { names, wishes }, Players { tracks: players.collect(), asked })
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
}

struct Player {
    frames: Arc<[Frame]>,
    strength: f32,
    /// The next frame to play.
    at: usize,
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
            self.at = 0;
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
}

impl Sound for Players {
    fn process(&mut self, out: &mut [Frame], _: f64, _: &Info<'_>) {
        out.fill(Frame::ZERO);
        if let Some(wishes) = self.asked.read() {
            self.tracks.iter_mut().zip(wishes).for_each(|(track, wish)| track.ask(wish));
        }
        self.tracks.iter_mut().for_each(|track| track.add_to(out));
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
