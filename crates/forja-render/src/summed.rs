#![allow(
    clippy::arithmetic_side_effects,
    reason = "a light has at most 4,096 cubes, which `PreparedLight::from_bytes` checks"
)]

use std::cell::RefCell;
use std::collections::BTreeMap;

use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::arrived::Arrivals;
use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::world::{Around, LEVELS};
use crate::{Frame, MOST_LEVELS, PreparedKind, PreparedLight, PreparedThing};

/// Numbers of the shader's `levels`: the boxes around the camera, and the levels of cubes after them.
pub(crate) const ALL_LEVELS: usize = LEVELS + MOST_LEVELS;
/// As in `prepared.wgsl`.
const PLACES: u32 = 5;
const CUBES_ACROSS: u32 = 27;
const SLOTS_ACROSS: u32 = 2048;
const NO_CUBE: f32 = 4096.0;
/// Slots for each cube of a level: with fewer than two, not all of them may have one.
const SLOTS_PER_CUBE: usize = 4;
/// As many as the half of a number of 32 bits can name.
const MOST_SLOTS: usize = 1 << 16;
/// Metres that a lamp may be from where it was until the light that it left there is all gone.
const LAMP_LEFT: f32 = 0.5;
/// Radians so close to a known direction of the sun that it is the same.
const SAME_SUN: f32 = 0.0001;

/// The light that was computed before the game is played, added up in the graphics card with the colour
/// that each source has now.
pub(crate) struct Summed {
    around: Around,
    sources: Vec<Source>,
    /// The places of each thing that it follows, with the number of each one and first the usual one.
    poses: BTreeMap<u64, Vec<(usize, PreparedThing)>>,
    /// For each cube, a bit for every source that lights it, where many share the same one.
    lit_by: Vec<u64>,
    sums: wgpu::Buffer,
    arrivals: Arrivals,
    cubes: wgpu::Buffer,
    /// The colour of each source in `sums`.
    colors: RefCell<Vec<Vec3>>,
}

struct Source {
    kind: PreparedKind,
    pose: u32,
    places: wgpu::Buffer,
    light: wgpu::Buffer,
    count: u32,
}

/// What adds it up.
pub(crate) struct Adder {
    add: wgpu::ComputePipeline,
    spread: wgpu::ComputePipeline,
    /// What `arrived.wgsl` does.
    pub(crate) change: wgpu::ComputePipeline,
}

impl Adder {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("summed.wgsl"));
        let source = concat!(include_str!("turn.wgsl"), include_str!("arrived.wgsl"));
        let arrived = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("arrived"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = |module, name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: None,
                module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self {
            add: pipeline(&module, "add"),
            spread: pipeline(&module, "spread"),
            change: pipeline(&arrived, "change"),
        }
    }

    pub(crate) fn run(
        device: &wgpu::Device,
        pass: &mut wgpu::ComputePass<'_>,
        pipeline: &wgpu::ComputePipeline,
        resources: &[(u32, wgpu::BindingResource<'_>)],
        groups: u32,
    ) {
        let entries: Vec<_> = resources
            .iter()
            .map(|(binding, it)| wgpu::BindGroupEntry { binding: *binding, resource: it.clone() })
            .collect();
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("prepared light"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.dispatch_workgroups(groups, 1, 1);
    }
}

impl Summed {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, light: &PreparedLight) -> Self {
        let storage = |bytes: &[u8]| {
            // An empty buffer cannot be bound.
            let contents = if bytes.is_empty() { &[0; 16] } else { bytes };
            create(device, contents, wgpu::BufferUsages::STORAGE)
        };
        let sources = light.sources.iter().map(|it| Source {
            kind: it.kind,
            pose: it.pose,
            places: storage(&words(&it.places)),
            light: storage(&words(it.light.as_flattened())),
            count: it.places.len() as u32,
        });
        let sources: Vec<Source> = sources.collect();
        let mut lit_by = vec![0_u64; light.places as usize];
        for (index, source) in light.sources.iter().enumerate() {
            for place in &source.places {
                if let Some(bits) = lit_by.get_mut(*place as usize) {
                    *bits |= 1 << (index % 64);
                }
            }
        }
        let mut poses: BTreeMap<u64, Vec<(usize, PreparedThing)>> = BTreeMap::new();
        for (number, pose) in (1..).zip(&light.poses) {
            let all = poses.entry(pose.id).or_insert_with(|| {
                light
                    .things
                    .iter()
                    .find(|it| it.id == pose.id)
                    .map(|it| (0, *it))
                    .into_iter()
                    .collect()
            });
            all.push((number, *pose));
        }
        let bits = |place: &u32| lit_by.get(*place as usize).copied().unwrap_or(0);
        let lit_by = light.cubes.iter().map(|it| it.iter().map(bits).fold(0, |a, b| a | b));
        Self {
            around: create_texture(device, queue, light),
            lit_by: lit_by.collect(),
            // They are zeros.
            sums: storage(&vec![0; light.places as usize * 96]),
            arrivals: Arrivals::new(device, light),
            cubes: storage(&words(light.cubes.as_flattened())),
            colors: RefCell::new(vec![Vec3::ZERO; sources.len()]),
            sources,
            poses,
        }
    }

    /// Adds what changed since the last picture, and gives what the shaders read.
    pub(crate) fn light(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        adder: &Adder,
        (frame, is_alone): (&Frame, bool),
    ) -> &Around {
        let mut colors = self.colors.borrow_mut();
        let suns = share_of_suns(self.sources.iter().map(|it| it.kind), frame);
        let poses = self.share_of_poses(frame);
        let is_sun = |it: &Source| matches!(it.kind, PreparedKind::Sun(_));
        let shares = self.sources.iter().zip(&suns);
        let usual = shares.filter(|it| is_sun(it.0) && it.0.pose == 0);
        let sunny: Vec<f32> = usual.map(|it| *it.1).collect();
        let mut steps = Vec::new();
        let mut bits = 0_u64;
        for (index, (source, old)) in self.sources.iter().zip(colors.iter_mut()).enumerate() {
            let now = color_of(source.kind, frame) * suns.get(index).copied().unwrap_or(1.0);
            let now = now * poses.get(source.pose as usize).copied().unwrap_or(0.0);
            let change = now - std::mem::replace(old, now);
            if change == Vec3::ZERO || source.count == 0 {
                continue;
            }
            bits |= 1 << (index % 64);
            let mut step = to_bytes(&change.to_array());
            step.extend(source.count.to_le_bytes());
            let is_sun = u32::from(is_sun(source));
            step.extend([is_sun, 0, 0, 0].map(u32::to_le_bytes).as_flattened());
            steps.push((source, create(device, &step, wgpu::BufferUsages::UNIFORM)));
        }
        if !self.arrivals.look(frame, !steps.is_empty()) && steps.is_empty() {
            return &self.around;
        }
        let mut pass = encoder.begin_compute_pass(&Default::default());
        for (source, step) in steps {
            let resources = [
                (0, step.as_entire_binding()),
                (1, source.places.as_entire_binding()),
                (2, source.light.as_entire_binding()),
                (3, self.sums.as_entire_binding()),
            ];
            Adder::run(device, &mut pass, &adder.add, &resources, source.count.div_ceil(64));
        }
        let mut changed =
            self.arrivals.change(device, &mut pass, adder, &self.sums, &sunny, (frame, is_alone));
        let lit = (0_u32..).zip(&self.lit_by).filter(|(_, it)| **it & bits > 0);
        changed.extend(lit.map(|it| it.0));
        changed.sort_unstable();
        changed.dedup();
        if !changed.is_empty() {
            let list = create(device, &words(&changed), wgpu::BufferUsages::STORAGE);
            let resources = [
                (0, list.as_entire_binding()),
                (1, self.cubes.as_entire_binding()),
                (2, self.sums.as_entire_binding()),
                (3, self.arrivals.changes.as_entire_binding()),
                (4, wgpu::BindingResource::TextureView(&self.around.1)),
            ];
            Adder::run(device, &mut pass, &adder.spread, &resources, changed.len() as u32);
        }
        &self.around
    }

    /// How much the light of each place of the things that it follows counts: that of the two nearest to
    /// where each thing is. The first one is the light of the usual places, which always counts.
    fn share_of_poses(&self, frame: &Frame) -> Vec<f32> {
        let count = self.poses.values().map(Vec::len).sum::<usize>();
        let mut shares = vec![0.0; count.max(1)];
        let mut give = |number: usize, share| {
            if let Some(it) = shares.get_mut(number) {
                *it = share;
            }
        };
        if !self.poses.is_empty() {
            let models = frame.models.iter().map(|it| &it.item);
            let coats = frame.coats.iter().map(|it| &it.item);
            for item in frame.items.iter().chain(models).chain(coats) {
                let Some(poses) = self.poses.get(&item.id) else { continue };
                let far = |it: &PreparedThing| it.far_from(item.position, item.rotation);
                let mut near: Vec<(f32, usize)> =
                    poses.iter().map(|(number, it)| (far(it), *number)).collect();
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                if let [(first, a), (second, b), ..] = near[..] {
                    let part = first / (first + second).max(f32::MIN_POSITIVE);
                    give(a, 1.0 - part);
                    give(b, part);
                }
            }
        }
        give(0, 1.0);
        shares
    }
}

/// The colour that a source has now, as in `Source::color` of the judge.
fn color_of(kind: PreparedKind, frame: &Frame) -> Vec3 {
    let of_sky = |color: fn(&forja_schema::Sky) -> [f32; 3]| frame.sky.as_ref().map(color);
    let color = match kind {
        PreparedKind::SkyTop => of_sky(|it| it.top).unwrap_or(frame.sun.ambient),
        PreparedKind::SkyHorizon => of_sky(|it| it.horizon).unwrap_or_default(),
        PreparedKind::SkyGround => of_sky(|it| it.ground).unwrap_or_default(),
        PreparedKind::Glow => [1.0; 3],
        PreparedKind::Sun(_) => frame.sun.color,
        PreparedKind::Lamp(id, place) => {
            let Some(lamp) = frame.lamps.iter().find(|it| it.item.id == id) else {
                return Vec3::ZERO;
            };
            let moved = Vec3::from(lamp.item.position).distance(place.into());
            return Vec3::from(lamp.lamp.color) * (1.0 - moved / LAMP_LEFT).max(0.0);
        }
    };
    color.into()
}

/// How much each source counts: all of it, but the directions of the sun share what the two that are
/// nearest to the one of now give.
fn share_of_suns(kinds: impl Iterator<Item = PreparedKind>, frame: &Frame) -> Vec<f32> {
    let now = Vec3::from(frame.sun.direction).normalize_or(Vec3::Y);
    let kinds: Vec<PreparedKind> = kinds.collect();
    let mut near: Vec<(f32, [f32; 3])> = Vec::new();
    for kind in &kinds {
        // Each place of a door has the same directions again.
        if let PreparedKind::Sun(toward) = *kind
            && near.iter().all(|it| it.1 != toward)
        {
            near.push((Vec3::from(toward).normalize_or(Vec3::Y).angle_between(now), toward));
        }
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let share = |toward: [f32; 3]| match near[..] {
        [(first, a), (second, b), ..] if first > SAME_SUN => {
            let part = first / (first + second);
            if toward == a {
                1.0 - part
            } else if toward == b {
                part
            } else {
                0.0
            }
        }
        [(_, a), ..] => f32::from(u8::from(toward == a)),
        [] => 0.0,
    };
    let of_kind = |kind: &PreparedKind| match kind {
        PreparedKind::Sun(toward) => share(*toward),
        _ => 1.0,
    };
    kinds.iter().map(of_kind).collect()
}

/// The texture of the shaders, with where each cube is and without any light yet.
fn create_texture(device: &wgpu::Device, queue: &wgpu::Queue, light: &PreparedLight) -> Around {
    let rows = (light.cubes.len() as u32).div_ceil(CUBES_ACROSS).saturating_mul(PLACES);
    let mut numbers = vec![0.0; ALL_LEVELS * 4];
    let mut slots = Vec::new();
    for (index, cubes) in light.levels.iter().enumerate() {
        let table = table_of(cubes);
        let has_cubes = f32::from(u8::from(!table.is_empty()));
        let first = rows as usize * SLOTS_ACROSS as usize + slots.len();
        let cell = light.coarsest / (1_u32 << index) as f32;
        let level = [first as f32, table.len().saturating_sub(1) as f32, has_cubes, cell];
        if let Some(numbers) = numbers.as_chunks_mut::<4>().0.get_mut(LEVELS + index) {
            *numbers = level;
        }
        slots.extend(table);
    }
    let slot_rows = (slots.len() as u32).div_ceil(SLOTS_ACROSS).max(1);
    slots.resize(slot_rows as usize * SLOTS_ACROSS as usize, [NO_CUBE; 4]);
    let size = wgpu::Extent3d {
        width: SLOTS_ACROSS,
        height: rows.saturating_add(slot_rows),
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("prepared light"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LIGHT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let halves = slots.iter().flatten().flat_map(|it| half::f16::from_f32(*it).to_le_bytes());
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { y: rows, ..Default::default() },
            ..texture.as_image_copy()
        },
        &halves.collect::<Vec<u8>>(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SLOTS_ACROSS.saturating_mul(8)),
            rows_per_image: None,
        },
        wgpu::Extent3d { height: slot_rows, ..size },
    );
    let numbers = create(device, &to_bytes(&numbers), wgpu::BufferUsages::UNIFORM);
    (numbers, texture.create_view(&Default::default()))
}

/// Where each cube of a level is found from its place. Each one is in one of two slots, so that a shader
/// looks in both without a loop.
fn table_of(cubes: &[([i32; 3], u32)]) -> Vec<[f32; 4]> {
    if cubes.is_empty() {
        return Vec::new();
    }
    let mut size = (cubes.len() * SLOTS_PER_CUBE).next_power_of_two();
    loop {
        if let Some(table) = table_with(cubes, size) {
            return table;
        }
        if size >= MOST_SLOTS {
            return Vec::new();
        }
        size *= 2;
    }
}

/// The same with `size` slots, if all of them have one.
fn table_with(cubes: &[([i32; 3], u32)], size: usize) -> Option<Vec<[f32; 4]>> {
    let mask = size - 1;
    let mut slots: Vec<Option<usize>> = vec![None; size];
    let two = |cube: usize| {
        let mixed = cubes.get(cube).map_or(0, |it| mixed_of(it.0)) as usize;
        [mixed & mask, (mixed >> 16) & mask]
    };
    for index in 0..cubes.len() {
        let (mut cube, mut slot) = (index, two(index)[0]);
        let mut moves = 0;
        // Who was there goes to its other slot.
        while let Some(before) = slots.get_mut(slot)?.replace(cube) {
            moves += 1;
            if moves > size {
                return None;
            }
            let [one, other] = two(before);
            (cube, slot) = (before, if slot == one { other } else { one });
        }
    }
    let place_of = |cube: Option<usize>| {
        let Some((place, number)) = cube.and_then(|it| cubes.get(it)) else { return [NO_CUBE; 4] };
        // Numbers of 16 bits have the whole ones up to here. What has the same name is too far to be mistaken.
        let [x, y, z] = place.map(|it| ((it.wrapping_add(2048) & 4095) - 2048) as f32);
        [x, y, z, *number as f32 - 2048.0]
    };
    Some(slots.into_iter().map(place_of).collect())
}

/// The same as in `prepared.wgsl`.
fn mixed_of(place: [i32; 3]) -> u32 {
    let [x, y, z] = place.map(i32::cast_unsigned);
    // Added up and not `^`, with which a place and the one across the middle often have the same number.
    let mixed = x
        .wrapping_mul(0x8da6_b343)
        .wrapping_add(y.wrapping_mul(0xd816_3841))
        .wrapping_add(z.wrapping_mul(0xcb1a_b31f));
    let mixed = (mixed ^ mixed >> 13).wrapping_mul(0x5bd1_e995);
    mixed ^ mixed >> 15
}

pub(crate) fn words(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|it| it.to_le_bytes()).collect()
}

pub(crate) fn create(
    device: &wgpu::Device,
    contents: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    let label = Some("prepared light");
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cube_is_in_one_of_its_two_slots() {
        for (count, side) in [(1, 1), (3, 2), (40, 4), (700, 9), (4096, 16)] {
            let place = |it: i32| [it % side - side / 2, it / side % side, it / side / side - 3];
            let cubes: Vec<_> = (0..count).map(|it| (place(it), it.cast_unsigned())).collect();
            let table = table_of(&cubes);
            assert_eq!(table.len(), (cubes.len() * SLOTS_PER_CUBE).next_power_of_two());
            for (place, number) in cubes {
                let mixed = mixed_of(place) as usize;
                let slots = [mixed, mixed >> 16].map(|it| table[it & (table.len() - 1)]);
                let [x, y, z] = place.map(|it| it as f32);
                assert!(slots.contains(&[x, y, z, number as f32 - 2048.0]), "{count} {place:?}");
            }
        }
        assert!(table_of(&[]).is_empty());
    }
}
