//! What the light around the camera remembers of its causes, and what changed since the last time.
//! An experiment: `FORJA_CLOSE` says how much of its own light a place may be wrong.
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use glam::Vec3;

use crate::things::Thing;
use crate::world::{LEVELS, Level};
use crate::{Frame, PlacedLamp};

/// As in `world_memory.wgsl`.
const WORDS: u64 = 3_805_056;
const GROUPS: u64 = 3_118_336;
const IN_GROUP: usize = 8;
const MOST_BOXES: usize = 128;
const BOXES: usize = 256;
const STATS: u64 = 192;
const MOST_LAMPS: usize = 16;

pub(crate) struct Memory {
    pub(crate) buffer: wgpu::Buffer,
    /// See `world_gather.wgsl`.
    pub(crate) mixing: wgpu::Buffer,
    /// The light after it bounced once.
    pub(crate) once: wgpu::TextureView,
    /// And after twice.
    pub(crate) again: wgpu::TextureView,
    close: f32,
    margin: f32,
    stamp: u32,
    slots: Vec<Option<Slot>>,
    levels: Option<[Level; LEVELS]>,
    lamps: Vec<([f32; 4], u64)>,
    sky: u64,
    /// What moved, before and after, in the last change.
    pub(crate) moved: Vec<[Vec3; 2]>,
}

struct Slot {
    bytes: Vec<u8>,
    bounds: [Vec3; 2],
}

/// The blocks of each box to write again, 256 of them.
pub(crate) type Blocks = [[bool; 256]; LEVELS];

impl Memory {
    pub(crate) fn new(device: &wgpu::Device, [once, again]: [wgpu::TextureView; 2]) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("memory"),
            size: WORDS * 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let mixing = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("mixing"),
                contents: include_bytes!("mixing.bin"),
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        let close = std::env::var("FORJA_CLOSE").ok().and_then(|it| it.parse().ok()).unwrap_or(0.0);
        let margin =
            std::env::var("FORJA_MARGIN").ok().and_then(|it| it.parse().ok()).unwrap_or(5.0);
        let (slots, lamps) = Default::default();
        Self {
            buffer,
            mixing,
            once,
            again,
            close,
            margin,
            stamp: 0,
            slots,
            levels: None,
            lamps,
            sky: 0,
            moved: Vec::new(),
        }
    }

    /// Everything is new.
    pub(crate) fn forget(&mut self) {
        self.slots.clear();
        self.levels = None;
    }

    pub(crate) fn stats_range() -> std::ops::Range<u64> {
        STATS * 4..(STATS + 6) * 4
    }

    /// Says what changed to the graphics card, and gives the blocks to write, with the things in
    /// the places where they stay while they exist.
    pub(crate) fn change(
        &mut self,
        queue: &wgpu::Queue,
        (frame, sky, levels): (&Frame, u64, &[Level; LEVELS]),
        things: Vec<Thing>,
    ) -> (Blocks, Vec<Thing>) {
        let mut blocks = [[false; 256]; LEVELS];
        let mut boxes: Vec<[Vec3; 2]> = Vec::new();
        let mut touch = |bounds: [Vec3; 2]| {
            join(&mut boxes, bounds);
            for (level, blocks) in levels.iter().zip(&mut blocks) {
                level.blocks_of(bounds).for_each(|block| blocks[block as usize] = true);
            }
        };
        let mut known: HashMap<Vec<u8>, Vec<usize>> = HashMap::new();
        for (place, slot) in self.slots.iter().enumerate().rev() {
            if let Some(slot) = slot {
                known.entry(slot.bytes.clone()).or_default().push(place);
            }
        }
        let mut stays = vec![false; self.slots.len()];
        let mut new = Vec::new();
        for thing in things {
            match known.get_mut(&thing.bytes).and_then(Vec::pop) {
                Some(place) => stays[place] = true,
                None => new.push(thing),
            }
        }
        for (slot, stays) in self.slots.iter_mut().zip(stays) {
            if !stays && let Some(old) = slot.take() {
                touch(old.bounds);
            }
        }
        let mut free = 0;
        for thing in new {
            touch(thing.bounds);
            while self.slots.get(free).is_some_and(Option::is_some) {
                free += 1;
            }
            let slot = Some(Slot { bytes: thing.bytes, bounds: thing.bounds });
            if free == self.slots.len() { self.slots.push(slot) } else { self.slots[free] = slot }
        }
        for (index, level) in levels.iter().enumerate() {
            if self.levels.is_none_or(|last| last[index] != *level) {
                blocks[index] = [true; 256];
            }
        }
        // Lamps that are not where or as they were, before and now.
        let lamps: Vec<_> = frame.lamps.iter().map(lamp_of).collect();
        let is_gone = |all: &[([f32; 4], u64)], it: &([f32; 4], u64)| !all.contains(it);
        let moved = lamps.iter().filter(|it| is_gone(&self.lamps, it));
        let moved = moved.chain(self.lamps.iter().filter(|it| is_gone(&lamps, it)));
        let mut spheres: Vec<[f32; 4]> = moved.map(|it| it.0).collect();
        self.moved.clone_from(&boxes);
        let is_dark = sky != self.sky || spheres.len() > MOST_LAMPS;
        let whole = self.levels.is_none();
        gather_near(&mut boxes);
        let together = boxes.len().div_ceil(MOST_BOXES).max(1);
        let boxes: Vec<_> = boxes.chunks(together).map(around_all).collect();
        let mut groups = vec![0_u32; LEVELS * MOST_BOXES / IN_GROUP * 8];
        spheres.truncate(MOST_LAMPS);
        self.stamp += 1;
        let mut words = vec![0_u32; BOXES + LEVELS * MOST_BOXES * 8];
        for (index, _) in blocks.iter().flatten().enumerate().filter(|(_, it)| **it) {
            words[index / 32] |= 1 << (index % 32);
        }
        words[120] = self.stamp;
        words[121] = boxes.len() as u32;
        for level in 0..LEVELS {
            // The rays of a box go on to the larger ones.
            let has_moved = |last: [Level; LEVELS]| last[level..] != levels[level..];
            words[184 + level] = (whole || self.levels.is_none_or(has_moved)).into();
            let mut wide = Vec::new();
            for (index, bounds) in boxes.iter().enumerate() {
                let around = levels[level..].iter().find(|it| it.has(*bounds));
                let more = around.or(levels.last()).map_or(0.0, |it| it.cell * self.margin);
                let [low, high] = [bounds[0] - more, bounds[1] + more];
                wide.push([low, high]);
                let at = BOXES + (level * MOST_BOXES + index) * 8;
                for (word, number) in words[at..]
                    .iter_mut()
                    .zip([low.extend(0.0), high.extend(0.0)].iter().flat_map(|it| it.to_array()))
                {
                    *word = number.to_bits();
                }
            }
            for (index, group) in wide.chunks(IN_GROUP).enumerate() {
                let [low, high] = around_all(group);
                let at = (level * MOST_BOXES / IN_GROUP + index) * 8;
                let numbers = [low.extend(0.0).to_array(), high.extend(0.0).to_array()].concat();
                for (word, number) in groups[at..].iter_mut().zip(numbers) {
                    *word = number.to_bits();
                }
            }
        }
        let groups: Vec<u8> = groups.into_iter().flat_map(u32::to_le_bytes).collect();
        queue.write_buffer(&self.buffer, GROUPS * 4, &groups);
        words[189] = is_dark.into();
        words[122] = self.close.to_bits();
        words[123] = spheres.len() as u32;
        for (word, number) in words[128..].iter_mut().zip(spheres.iter().flatten()) {
            *word = number.to_bits();
        }
        let bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
        // The counts stay.
        queue.write_buffer(&self.buffer, 0, &bytes[..STATS as usize * 4]);
        queue.write_buffer(&self.buffer, BOXES as u64 * 4, &bytes[BOXES * 4..]);
        (self.levels, self.lamps, self.sky) = (Some(*levels), lamps, sky);
        let empty = || Thing { bytes: vec![0; 112], bounds: [Vec3::INFINITY, Vec3::NEG_INFINITY] };
        let kept = self.slots.iter().map(|slot| {
            slot.as_ref()
                .map_or_else(empty, |it| Thing { bytes: it.bytes.clone(), bounds: it.bounds })
        });
        (blocks, kept.collect())
    }
}

/// Joins what is almost in the same place, as a thing before and after a step.
fn join(boxes: &mut Vec<[Vec3; 2]>, [low, high]: [Vec3; 2]) {
    let size = |[low, high]: [Vec3; 2]| (high - low).element_product();
    for other in boxes.iter_mut() {
        let both = [other[0].min(low), other[1].max(high)];
        if size(both) <= (size(*other) + size([low, high])) * 1.2 {
            *other = both;
            return;
        }
    }
    boxes.push([low, high]);
}

fn lamp_of(it: &PlacedLamp) -> ([f32; 4], u64) {
    let [x, y, z] = it.item.position;
    let mut hasher = DefaultHasher::new();
    format!("{:?}{:?}", it.lamp, it.item).hash(&mut hasher);
    ([x, y, z, it.lamp.reach], hasher.finish())
}

fn around_all(boxes: &[[Vec3; 2]]) -> [Vec3; 2] {
    let none = [Vec3::INFINITY, Vec3::NEG_INFINITY];
    boxes.iter().fold(none, |all, it| [all[0].min(it[0]), all[1].max(it[1])])
}

/// Orders the boxes so that each [`IN_GROUP`] of them are near each other.
fn gather_near(boxes: &mut [[Vec3; 2]]) {
    if boxes.len() <= IN_GROUP {
        return;
    }
    let [low, high] = around_all(boxes);
    let axis = (high - low).max_position();
    boxes.sort_by(|a, b| (a[0] + a[1])[axis].total_cmp(&(b[0] + b[1])[axis]));
    let half = (boxes.len() / 2).next_multiple_of(IN_GROUP);
    let (first, second) = boxes.split_at_mut(half);
    gather_near(first);
    gather_near(second);
}
