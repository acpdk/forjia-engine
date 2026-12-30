//! A mix made where the memory of the game is out of reach. Everything crosses as bytes, which both
//! sides must read alike, so both are built from the same version of this crate.

use std::collections::BTreeMap;

use forja_schema::{Camera, MusicTrack, Projection, SOUND_RATE, SoundLoop, parse_sounds};
use kira::Frame;
use kira::sound::static_sound::StaticSoundData;
use serde::{Deserialize, Serialize};

use crate::loops::PlacedLoop;
use crate::music::count;
use crate::path_filter::PathModel;
use crate::place::SoundSource;
use crate::{Mixer, RoomBox, SoundBank, Voices, Volumes};

const BYTES_PER_FRAME: usize = 8;

/// What a [`Station`] must be told before anything is heard, in this order. Each recording is let go
/// as soon as it is given.
pub type Orders = Box<dyn Iterator<Item = Vec<u8>>>;

#[derive(Deserialize, Serialize)]
enum Order<'a> {
    /// A file, with its frames as they are in memory: left and right, 32 bits each.
    Recording {
        file: &'a str,
        frames: &'a [u8],
    },
    /// The list of sounds in JSON, when all its files have arrived.
    Start {
        list: &'a str,
        volumes: Volumes,
    },
    Play {
        kind: &'a str,
        source: Option<SoundSource>,
        #[serde(with = "PlainCamera")]
        camera: Camera,
    },
    Loops {
        #[serde(borrow)]
        loops: Vec<PlacedLoop<'a>>,
        #[serde(with = "PlainCamera")]
        camera: Camera,
        seconds: f32,
    },
    Headphones,
    Rooms {
        #[serde(borrow)]
        rooms: Vec<RoomBox<'a>>,
        #[serde(with = "PlainCamera")]
        camera: Camera,
    },
    Music(#[serde(borrow)] Vec<MusicTrack<'a>>),
}

/// [`Camera`] is written for JSON, in a way that needs the names of its fields to be read.
#[derive(Deserialize, Serialize)]
#[serde(remote = "Camera")]
struct PlainCamera {
    position: [f32; 3],
    target: [f32; 3],
    #[serde(with = "PlainProjection")]
    projection: Projection,
}

#[derive(Deserialize, Serialize)]
#[serde(remote = "Projection")]
enum PlainProjection {
    Perspective { fov_degrees: f32 },
    Orthographic { height: f32 },
}

/// What only the station knows.
#[derive(Default, Deserialize, Serialize)]
struct Report {
    loops_heard: BTreeMap<String, u64>,
    echoes_heard: BTreeMap<String, u64>,
    most_loop_voices: usize,
    dropped: u64,
    limited_db: f32,
}

/// Tells a [`Station`] what to play, as a [`Mixer`] is told.
pub struct FarMixer {
    orders: Vec<u8>,
    has_loops: bool,
    music_heard: BTreeMap<String, u64>,
    last_music: Vec<u8>,
    path_model: PathModel,
    played: BTreeMap<String, u64>,
    report: Report,
}

impl FarMixer {
    /// The game's side of the mix, and what the station needs to begin.
    pub fn new(bank: SoundBank, volumes: Volumes) -> (Self, Orders) {
        let SoundBank { cues, loops, music, recordings, list, echoes, path_model, .. } = bank;
        let mixer = Self {
            orders: Vec::new(),
            has_loops: !loops.is_empty(),
            music_heard: music.keys().map(|name| (name.clone(), 0)).collect(),
            last_music: Vec::new(),
            path_model,
            played: cues.keys().map(|kind| (kind.clone(), 0)).collect(),
            report: Report {
                loops_heard: loops.keys().map(|name| (name.clone(), 0)).collect(),
                echoes_heard: echoes.keys().map(|name| (name.clone(), 0)).collect(),
                ..Report::default()
            },
        };
        // They share the memory of the recordings.
        drop((cues, loops, music));
        let recordings = recordings.into_iter().map(|(file, data)| {
            let frames: Vec<u8> = data.frames.iter().flat_map(bytes_of).collect();
            written(&Order::Recording { file: &file, frames: &frames })
        });
        let start = move || {
            let list = list.and_then(|list| serde_json::to_string(&list).ok()).unwrap_or_default();
            written(&Order::Start { list: &list, volumes })
        };
        (mixer, Box::new(recordings.chain(std::iter::once_with(start))))
    }

    /// As [`Mixer::play`].
    pub fn play(&mut self, kind: &str, source: Option<SoundSource>, camera: &Camera) {
        if let Some(times) = self.played.get_mut(kind) {
            *times = times.saturating_add(1);
            self.orders.extend(written(&Order::Play { kind, source, camera: camera.clone() }));
        }
    }

    /// As [`Mixer::set_loops`].
    pub fn set_loops(
        &mut self,
        loops: &[SoundLoop],
        source_of: impl Fn(&str) -> Option<SoundSource>,
        camera: &Camera,
        seconds: f32,
    ) {
        if self.has_loops {
            let loops = PlacedLoop::all(loops, source_of);
            self.orders.extend(written(&Order::Loops { loops, camera: camera.clone(), seconds }));
        }
    }

    /// As [`Mixer::has_occlusion`].
    pub fn has_occlusion(&self) -> bool {
        self.path_model.occlusion
    }

    /// As [`Mixer::use_headphones`].
    pub fn use_headphones(&mut self) {
        self.orders.extend(written(&Order::Headphones));
    }

    /// As [`Mixer::hear_rooms`].
    pub fn hear_rooms<'a>(
        &mut self,
        rooms: impl IntoIterator<Item = RoomBox<'a>>,
        camera: &Camera,
    ) {
        let echoes = &self.report.echoes_heard;
        if !echoes.is_empty() {
            let rooms = rooms.into_iter().filter(|room| echoes.contains_key(room.name)).collect();
            self.orders.extend(written(&Order::Rooms { rooms, camera: camera.clone() }));
        }
    }

    /// As [`Mixer::set_music`]. The station is only told of what changes.
    pub fn set_music(&mut self, tracks: &[MusicTrack<'_>]) {
        count(&mut self.music_heard, tracks);
        let order = written(&Order::Music(tracks.to_vec()));
        if !self.music_heard.is_empty() && order != self.last_music {
            self.orders.extend(&order);
            self.last_music = order;
        }
    }

    /// Everything to tell the station since the last time, or nothing.
    pub fn take_orders(&mut self) -> Option<Vec<u8>> {
        Some(std::mem::take(&mut self.orders)).filter(|orders| !orders.is_empty())
    }

    /// Reads the last answer of [`Station::report`].
    pub fn note(&mut self, report: &[u8]) {
        if let Ok(report) = postcard::from_bytes(report) {
            self.report = report;
        }
    }

    /// As [`Mixer::played`], also for what the station was not told.
    pub fn played(&self) -> &BTreeMap<String, u64> {
        &self.played
    }

    /// As [`Mixer::music_heard`], also for what the station was not told.
    pub fn music_heard(&self) -> &BTreeMap<String, u64> {
        &self.music_heard
    }

    /// As [`Mixer::loops_heard`], until the last report.
    pub fn loops_heard(&self) -> &BTreeMap<String, u64> {
        &self.report.loops_heard
    }

    /// As [`Mixer::echoes_heard`], until the last report.
    pub fn echoes_heard(&self) -> &BTreeMap<String, u64> {
        &self.report.echoes_heard
    }

    /// As [`Mixer::most_loop_voices`], until the last report.
    pub fn most_loop_voices(&self) -> usize {
        self.report.most_loop_voices
    }

    /// As [`Mixer::dropped`], until the last report.
    pub fn dropped(&self) -> u64 {
        self.report.dropped
    }

    /// As [`Mixer::limited_db`], until the last report.
    pub fn limited_db(&self) -> f32 {
        self.report.limited_db
    }
}

/// The whole mix, on the thread that feeds the speakers.
#[derive(Default)]
pub struct Station {
    recordings: BTreeMap<String, StaticSoundData>,
    playing: Option<(Mixer, Voices)>,
}

impl Station {
    /// Does what a [`FarMixer`] says. What it does not understand is left out.
    pub fn obey(&mut self, mut orders: &[u8]) {
        while let Ok((order, rest)) = postcard::take_from_bytes(orders) {
            self.follow(order);
            orders = rest;
        }
    }

    fn follow(&mut self, order: Order<'_>) {
        match (order, &mut self.playing) {
            (Order::Recording { file, frames }, _) => {
                self.recordings.insert(file.to_string(), recording(frames));
            }
            (Order::Start { list, volumes }, _) => {
                let recordings = std::mem::take(&mut self.recordings);
                if let Ok(list) = parse_sounds(list) {
                    let bank = SoundBank::assemble(&list, |_, file| recordings.get(file).cloned());
                    self.playing = Some(Mixer::new(bank, volumes));
                }
            }
            (Order::Play { kind, source, camera }, Some((mixer, _))) => {
                mixer.play(kind, source, &camera);
            }
            (Order::Loops { loops, camera, seconds }, Some((mixer, _))) => {
                mixer.loops.set(&loops, &camera, seconds);
            }
            (Order::Headphones, Some((mixer, _))) => mixer.use_headphones(),
            (Order::Rooms { rooms, camera }, Some((mixer, _))) => mixer.hear_rooms(rooms, &camera),
            (Order::Music(tracks), Some((mixer, _))) => mixer.set_music(&tracks),
            (_, None) => {}
        }
    }

    /// As [`Voices::fill`]; silence until everything has arrived.
    pub fn fill(&mut self, samples: &mut [f32]) {
        match &mut self.playing {
            Some((_, voices)) => voices.fill(samples),
            None => samples.fill(0.0),
        }
    }

    /// How the mix goes, for [`FarMixer::note`]; nothing until it starts.
    pub fn report(&self) -> Option<Vec<u8>> {
        let (mixer, _) = self.playing.as_ref()?;
        Some(written(&Report {
            loops_heard: mixer.loops_heard().clone(),
            echoes_heard: mixer.echoes_heard().clone(),
            most_loop_voices: mixer.most_loop_voices(),
            dropped: mixer.dropped(),
            limited_db: mixer.limited_db(),
        }))
    }
}

/// Only something without a known length cannot be written, and nothing here is like that.
fn written(it: &impl Serialize) -> Vec<u8> {
    postcard::to_stdvec(it).unwrap_or_default()
}

fn bytes_of(frame: &Frame) -> [u8; BYTES_PER_FRAME] {
    let [a, b, c, d] = frame.left.to_le_bytes();
    let [e, f, g, h] = frame.right.to_le_bytes();
    [a, b, c, d, e, f, g, h]
}

fn recording(bytes: &[u8]) -> StaticSoundData {
    let (frames, _) = bytes.as_chunks::<BYTES_PER_FRAME>();
    let frames = frames.iter().map(|&[a, b, c, d, e, f, g, h]| {
        Frame::new(f32::from_le_bytes([a, b, c, d]), f32::from_le_bytes([e, f, g, h]))
    });
    StaticSoundData {
        sample_rate: SOUND_RATE,
        frames: frames.collect(),
        settings: Default::default(),
        slice: None,
    }
}

#[cfg(test)]
#[path = "far_tests.rs"]
mod tests;
