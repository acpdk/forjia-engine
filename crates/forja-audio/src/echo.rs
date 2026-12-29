//! The echo of the room where the player hears, by a Scattering Delay Network (De Sena and others,
//! 2015, <https://arxiv.org/abs/1502.05751>): sound goes from the player to each wall and back, and
//! from every wall to the other five. The size of the room gives the times and its walls the rest, so
//! nothing has to be computed or stored for each room.
//!
//! It only adds, multiplies and takes square roots, which give the same bits on every system.
#![deny(clippy::disallowed_methods)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use forja_schema::{SOUND_RATE, Walls};
use kira::Frame;
use kira::command::{CommandReader, CommandWriter, command_writer_and_reader};
use kira::effect::Effect;
use kira::info::Info;

use crate::place::WIDEST_PAN;

const WALLS: usize = 6;
/// Longest way of sound without a wall, in samples: 117 metres. It is a power of two.
const LONGEST: usize = 1 << 14;
const SAMPLES_PER_METRE: f32 = SOUND_RATE as f32 / 343.0;
/// A sound is made as if it were this far.
const REFERENCE_METRES: f32 = 4.0;
/// The part of a change that is done in each sample: most of it is done in 40 ms.
const GLIDE: f32 = 0.000_5;
/// What is left after each sample of an echo whose place another room needs, and of the change when the
/// player enters or leaves: most of it is done in 1 ms, and all in 10.
const FADE: f32 = 0.98;
/// The part of the lowest tones, under 25 per second, that is left out in each sample. Nobody hears them
/// and in a closed room they would pile up.
const RUMBLE: f32 = 0.003;
/// Below this nothing is heard. Smaller and smaller numbers would also make a processor slow.
const NOTHING: f32 = 1e-9;
/// Where each wall sends sound from, along its two sides. Uneven places make uneven times, without
/// which a cube would ring like metal.
const PLACES: [[f32; 2]; WALLS] =
    [[0.41, 0.56], [0.63, 0.38], [0.35, 0.47], [0.57, 0.66], [0.46, 0.32], [0.68, 0.53]];

/// The room where the player hears, seen from inside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Inside {
    pub room: Room,
    /// From the middle of the room, along its axes, in metres.
    pub ear: [f32; 3],
    /// The right side of the screen, along the axes of the room.
    pub right: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    pub size: [f32; 3],
    pub walls: Bounce,
}

/// What a wall does to the sound that hits it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bounce {
    /// The strength that comes back.
    returned: f32,
    /// How much of the high tones that is: 1 is all.
    clear: f32,
    /// How loud the whole echo is.
    volume: f32,
}

impl Bounce {
    pub(crate) fn new(walls: Walls, volume: f32) -> Self {
        // The share of the energy that the wall takes, and how clear the rest is.
        let (taken, clear) = match walls {
            Walls::Tile => (0.03, 0.95),
            Walls::Stone => (0.06, 0.9),
            Walls::Wood => (0.15, 0.75),
            Walls::Cloth => (0.5, 0.4),
        };
        Self { returned: f32::sqrt(1.0 - taken), clear, volume }
    }
}

/// The effect that adds the echo to the sounds of events and loops.
pub(crate) struct Echo {
    /// The one of the room now and the one that still sounds from the room before.
    networks: [Network; 2],
    now: usize,
    wanted: Option<Inside>,
    reader: CommandReader<Option<Inside>>,
}

impl Echo {
    pub(crate) fn new() -> (Self, CommandWriter<Option<Inside>>) {
        let (writer, reader) = command_writer_and_reader();
        let networks = [Network::new(), Network::new()];
        (Self { networks, now: 0, wanted: None, reader }, writer)
    }

    /// Lets the wanted room sound, once the echo whose place it needs has ended.
    fn follow(&mut self) {
        let Some(inside) = self.wanted else {
            self.networks[self.now].is_open = false;
            return;
        };
        let other = 1 - self.now;
        let holds = |network: &Network| network.room == Some(inside.room);
        if !holds(&self.networks[self.now]) {
            if !holds(&self.networks[other]) && self.networks[other].room.is_some() {
                self.networks[other].is_leaving = true;
                return;
            }
            self.networks[self.now].is_open = false;
            self.now = other;
        }
        self.networks[self.now].enter(inside);
    }

    fn add_to(&mut self, frames: &mut [Frame]) {
        self.follow();
        let [one, other] = &mut self.networks;
        if one.room.is_none() && other.room.is_none() {
            return;
        }
        for frame in frames {
            let sound = (frame.left + frame.right) / 2.0;
            for network in [&mut *one, &mut *other] {
                if network.room.is_some() {
                    let [left, right] = network.next(sound);
                    *frame += Frame::new(left, right);
                }
            }
        }
    }
}

impl Effect for Echo {
    fn on_start_processing(&mut self) {
        if let Some(wanted) = self.reader.read() {
            self.wanted = wanted;
        }
    }

    fn process(&mut self, frames: &mut [Frame], _: f64, _: &Info) {
        self.add_to(frames);
    }
}

/// The way of sound to one wall and back.
#[derive(Clone, Copy, Default)]
struct Path {
    /// In samples, one way.
    delay: f32,
    left: f32,
    right: f32,
}

impl Path {
    fn move_to(&mut self, wanted: Self) {
        self.delay += (wanted.delay - self.delay) * GLIDE;
        self.left += (wanted.left - self.left) * GLIDE;
        self.right += (wanted.right - self.right) * GLIDE;
    }
}

struct Network {
    /// Nothing when it is silent and free.
    room: Option<Room>,
    /// Whether it hears new sounds.
    is_open: bool,
    /// How much of them it hears, which changes little by little.
    opening: f32,
    rumble: f32,
    /// Whether another room needs its place.
    is_leaving: bool,
    volume: f32,
    /// Samples since it began, and those since it was last heard.
    age: usize,
    quiet: usize,
    paths: [Path; WALLS],
    wanted: [Path; WALLS],
    /// Samples between each two walls.
    ways: [[usize; WALLS]; WALLS],
    /// What the filter of each way remembers.
    kept: [[f32; WALLS]; WALLS],
    source: Line,
    walls: [Line; WALLS],
    /// By the wall where the sound comes from and the one where it goes.
    lines: [[Line; WALLS]; WALLS],
}

impl Network {
    fn new() -> Self {
        let line = |_| Line(vec![0.0; LONGEST].into());
        Self {
            room: None,
            is_open: false,
            opening: 0.0,
            rumble: 0.0,
            is_leaving: false,
            volume: 0.0,
            age: 0,
            quiet: 0,
            paths: Default::default(),
            wanted: Default::default(),
            ways: Default::default(),
            kept: Default::default(),
            source: line(0),
            walls: std::array::from_fn(line),
            lines: std::array::from_fn(|_| std::array::from_fn(line)),
        }
    }

    fn enter(&mut self, inside: Inside) {
        self.wanted = paths_of(&inside);
        if self.room != Some(inside.room) {
            self.room = Some(inside.room);
            (self.opening, self.rumble) = (0.0, 0.0);
            (self.age, self.volume) = (0, inside.room.walls.volume);
            self.paths = self.wanted;
            self.ways = ways_of(inside.room.size);
            self.kept = Default::default();
        }
        (self.is_open, self.is_leaving, self.quiet) = (true, false, 0);
    }

    /// The echo of one more sample, left and right.
    fn next(&mut self, sound: f32) -> [f32; 2] {
        let Some(Room { walls: Bounce { returned, clear, volume }, .. }) = self.room else {
            return [0.0; 2];
        };
        let wanted = if self.is_open { 1.0 } else { 0.0 };
        self.opening = wanted + (self.opening - wanted) * FADE;
        let sound = sound * self.opening;
        self.rumble += (sound - self.rumble) * RUMBLE;
        self.source.write(self.age, sound - self.rumble);
        let mut arrived = [[0.0; WALLS]; WALLS];
        for (from, lines) in self.lines.iter().enumerate() {
            for (to, line) in lines.iter().enumerate().filter(|(to, _)| *to != from) {
                arrived[to][from] = line.read(self.age, self.ways[from][to]);
            }
        }
        let mut heard = [0.0; 2];
        for wall in 0..WALLS {
            let path = &mut self.paths[wall];
            path.move_to(self.wanted[wall]);
            let from_player = self.source.read_between(self.age, path.delay);
            let pressure = from_player + 0.4 * arrived[wall].iter().sum::<f32>();
            self.walls[wall].write(self.age, pressure);
            let back = self.walls[wall].read_between(self.age, path.delay);
            heard[0] += back * path.left;
            heard[1] += back * path.right;
            for to in (0..WALLS).filter(|to| *to != wall) {
                let kept = &mut self.kept[wall][to];
                let leaves = pressure - from_player / 2.0 - arrived[wall][to];
                *kept += (leaves - *kept) * clear;
                if kept.abs() < NOTHING {
                    *kept = 0.0;
                }
                self.lines[wall][to].write(self.age, *kept * returned);
            }
        }
        self.age += 1;
        // An echo that was leaving may be wanted again.
        self.volume = if self.is_leaving {
            self.volume * FADE
        } else {
            volume + (self.volume - volume) * FADE
        };
        heard = heard.map(|sample| sample * self.volume);
        self.rest(heard);
        heard
    }

    /// Frees it once its echo has ended.
    fn rest(&mut self, heard: [f32; 2]) {
        let is_quiet = heard.iter().all(|sample| sample.abs() < 1e-6);
        self.quiet = if is_quiet { self.quiet + 1 } else { 0 };
        let has_ended = !self.is_open && self.quiet > 2 * LONGEST;
        if has_ended || self.volume < 1e-5 {
            (self.room, self.is_leaving) = (None, false);
        }
    }
}

/// Samples of the past. What is older than the network counts as silence, so that a new room does
/// not have to clear them.
struct Line(Box<[f32]>);

impl Line {
    fn write(&mut self, now: usize, sample: f32) {
        self.0[now % LONGEST] = sample;
    }

    fn read(&self, now: usize, delay: usize) -> f32 {
        if delay > now { 0.0 } else { self.0[(now - delay) % LONGEST] }
    }

    /// `delay` is never negative.
    fn read_between(&self, now: usize, delay: f32) -> f32 {
        let whole = delay as usize;
        let part = delay - whole as f32;
        let (near, far) = (self.read(now, whole), self.read(now, whole + 1));
        near + (far - near) * part
    }
}

/// Two samples are needed between two places of the past.
fn samples_in(metres: f32) -> f32 {
    (metres * SAMPLES_PER_METRE).clamp(1.0, (LONGEST - 2) as f32)
}

/// The walls go in twos: the one before the middle along each axis, and the one behind it.
fn paths_of(Inside { room, ear, right }: &Inside) -> [Path; WALLS] {
    std::array::from_fn(|wall| {
        let (axis, side) = (wall / 2, if wall.is_multiple_of(2) { -1.0 } else { 1.0 });
        let metres = (room.size[axis] / 2.0 - side * ear[axis]).max(0.0);
        let strength = REFERENCE_METRES / (REFERENCE_METRES + 2.0 * metres);
        let pan = side * right[axis] * WIDEST_PAN;
        Path {
            delay: samples_in(metres),
            left: strength * f32::sqrt((1.0 - pan) / 2.0),
            right: strength * f32::sqrt((1.0 + pan) / 2.0),
        }
    })
}

fn ways_of(size: [f32; 3]) -> [[usize; WALLS]; WALLS] {
    let place = |wall: usize| {
        let mut place = size;
        let axis = wall / 2;
        place[axis] = if wall.is_multiple_of(2) { 0.0 } else { size[axis] };
        for (turn, part) in PLACES[wall].iter().enumerate() {
            place[(axis + 1 + turn) % 3] *= part;
        }
        place
    };
    std::array::from_fn(|from| {
        std::array::from_fn(|to| {
            let apart = place(from).into_iter().zip(place(to)).map(|(a, b)| (a - b) * (a - b));
            samples_in(f32::sqrt(apart.sum())) as usize
        })
    })
}

#[cfg(test)]
#[path = "echo_tests.rs"]
mod tests;
