//! How a sound that is about to start is put together, from its recording to the ears.

use forja_schema::SOUND_RATE;
use kira::info::Info;
use kira::sound::static_sound::StaticSoundData;
use kira::sound::{Sound, SoundData};
use kira::{Frame, Panning};

use crate::ahead::{Coming, Early};
use crate::head::Head;
use crate::path_filter::{PathFilter, PathLoss};

/// What all the sounds of a group have in common.
#[derive(Clone)]
pub(crate) struct Bus {
    pub coming: Coming,
    /// Its strength.
    pub volume: f32,
    pub for_headphones: bool,
}

/// A sound that is ready for Kira.
pub(crate) struct Ready(pub Box<dyn Sound>);

impl SoundData for Ready {
    type Error = ();
    type Handle = ();

    fn into_sound(self) -> Result<(Box<dyn Sound>, ()), ()> {
        Ok((self.0, ()))
    }
}

impl Ready {
    /// A recording, from the side `pan` of the speakers.
    pub(crate) fn recording(
        data: StaticSoundData,
        pan: f32,
        way: PathLoss,
        group: &Bus,
    ) -> Option<Self> {
        // In headphones the head makes the side.
        let own_pan = if group.for_headphones { Panning::CENTER } else { Panning(pan) };
        let (mut sound, _) = data.panning(own_pan).into_sound().ok()?;
        if way != PathLoss::CLEAR {
            sound = Box::new(Filtered { sound, filter: PathFilter::new(way) });
        }
        if group.for_headphones {
            sound = Box::new(Head::new(sound, pan).0);
        }
        Some(Self(Box::new(Early::new(sound, &group.coming, group.volume))))
    }
}

struct Filtered {
    sound: Box<dyn Sound>,
    filter: PathFilter,
}

impl Sound for Filtered {
    fn on_start_processing(&mut self) {
        self.sound.on_start_processing();
    }

    fn process(&mut self, frames: &mut [Frame], seconds: f64, info: &Info) {
        self.sound.process(frames, seconds, info);
        self.filter.hear(frames);
    }

    fn finished(&self) -> bool {
        self.sound.finished()
    }
}

/// Samples in `seconds`.
pub(crate) fn samples_in(seconds: f32) -> f32 {
    seconds * SOUND_RATE as f32
}
