#![allow(
    clippy::arithmetic_side_effects,
    reason = "a light has at most 4,096 cubes, which `PreparedLight::from_bytes` checks"
)]

use std::cell::RefCell;

use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::world::{Around, LEVELS};
use crate::{Frame, MOST_LEVELS, PreparedKind, PreparedLight};

/// Numbers of the shader's `levels`: the boxes around the camera, and the levels of cubes after them.
pub(crate) const ALL_LEVELS: usize = LEVELS + MOST_LEVELS;
/// As in `prepared.wgsl`.
const PLACES: u32 = 5;
const CUBES_ACROSS: u32 = 27;
const SLOTS_ACROSS: u32 = 2048;
const NO_CUBE: f32 = 4096.0;
/// Slots for each cube of a level, so that nearly always the first one that is looked at has it.
const SLOTS_PER_CUBE: usize = 4;
/// Metres that a lamp may be from where it was until the light that it left there is all gone.
const LAMP_LEFT: f32 = 0.5;
/// Radians so close to a known direction of the sun that it is the same.
const SAME_SUN: f32 = 0.0001;

/// The light that was computed before the game is played, added up in the graphics card with the colour
/// that each source has now.
pub(crate) struct Summed {
    around: Around,
    sources: Vec<Source>,
    /// For each cube, a bit for every source that lights it, where many share the same one.
    lit_by: Vec<u64>,
    sums: wgpu::Buffer,
    cubes: wgpu::Buffer,
    /// The colour of each source in `sums`.
    colors: RefCell<Vec<Vec3>>,
}

struct Source {
    kind: PreparedKind,
    places: wgpu::Buffer,
    light: wgpu::Buffer,
    count: u32,
}

/// What adds it up.
pub(crate) struct Adder {
    add: wgpu::ComputePipeline,
    spread: wgpu::ComputePipeline,
}

impl Adder {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("summed.wgsl"));
        let pipeline = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: None,
                module: &module,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Self { add: pipeline("add"), spread: pipeline("spread") }
    }

    fn run(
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
        let bits = |place: &u32| lit_by.get(*place as usize).copied().unwrap_or(0);
        let lit_by = light.cubes.iter().map(|it| it.iter().map(bits).fold(0, |a, b| a | b));
        Self {
            around: create_texture(device, queue, light),
            lit_by: lit_by.collect(),
            // They are zeros.
            sums: storage(&vec![0; light.places as usize * 48]),
            cubes: storage(&words(light.cubes.as_flattened())),
            colors: RefCell::new(vec![Vec3::ZERO; sources.len()]),
            sources,
        }
    }

    /// Adds what changed since the last picture, and gives what the shaders read.
    pub(crate) fn light(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        adder: &Adder,
        frame: &Frame,
    ) -> &Around {
        let mut colors = self.colors.borrow_mut();
        let suns = share_of_suns(self.sources.iter().map(|it| it.kind), frame);
        let mut steps = Vec::new();
        let mut bits = 0_u64;
        for (index, (source, old)) in self.sources.iter().zip(colors.iter_mut()).enumerate() {
            let now = color_of(source.kind, frame) * suns.get(index).copied().unwrap_or(1.0);
            let change = now - std::mem::replace(old, now);
            if change == Vec3::ZERO || source.count == 0 {
                continue;
            }
            bits |= 1 << (index % 64);
            let mut step = to_bytes(&change.to_array());
            step.extend(source.count.to_le_bytes());
            steps.push((source, create(device, &step, wgpu::BufferUsages::UNIFORM)));
        }
        if steps.is_empty() {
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
        let changed = (0_u32..).zip(&self.lit_by).filter(|(_, it)| **it & bits > 0);
        let changed: Vec<u32> = changed.map(|it| it.0).collect();
        if !changed.is_empty() {
            let list = create(device, &words(&changed), wgpu::BufferUsages::STORAGE);
            let resources = [
                (0, list.as_entire_binding()),
                (1, self.cubes.as_entire_binding()),
                (2, self.sums.as_entire_binding()),
                (4, wgpu::BindingResource::TextureView(&self.around.1)),
            ];
            Adder::run(device, &mut pass, &adder.spread, &resources, changed.len() as u32);
        }
        &self.around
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
    let mut shares = Vec::new();
    let mut near = Vec::new();
    for (index, kind) in kinds.enumerate() {
        let PreparedKind::Sun(toward) = kind else {
            shares.push(1.0);
            continue;
        };
        shares.push(0.0);
        near.push((Vec3::from(toward).normalize_or(Vec3::Y).angle_between(now), index));
    }
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut give = |index: usize, share| {
        if let Some(it) = shares.get_mut(index) {
            *it = share;
        }
    };
    match near[..] {
        [(first, a), (second, b), ..] if first > SAME_SUN => {
            let part = first / (first + second);
            give(a, 1.0 - part);
            give(b, part);
        }
        [(_, a), ..] => give(a, 1.0),
        [] => {}
    }
    shares
}

/// The texture of the shaders, with where each cube is and without any light yet.
fn create_texture(device: &wgpu::Device, queue: &wgpu::Queue, light: &PreparedLight) -> Around {
    let rows = (light.cubes.len() as u32).div_ceil(CUBES_ACROSS).saturating_mul(PLACES);
    let mut numbers = vec![0.0; ALL_LEVELS * 4];
    let mut slots = Vec::new();
    for (index, cubes) in light.levels.iter().enumerate() {
        let (table, longest) = table_of(cubes);
        let first = rows as usize * SLOTS_ACROSS as usize + slots.len();
        let cell = light.coarsest / (1_u32 << index) as f32;
        let level = [first as f32, table.len().saturating_sub(1) as f32, longest as f32, cell];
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

/// Where each cube of a level is found from its place, and the most slots to look in.
fn table_of(cubes: &[([i32; 3], u32)]) -> (Vec<[f32; 4]>, usize) {
    if cubes.is_empty() {
        return (Vec::new(), 0);
    }
    let mut table = vec![[NO_CUBE; 4]; (cubes.len() * SLOTS_PER_CUBE).next_power_of_two()];
    let mask = table.len() - 1;
    let mut longest = 0;
    for (place, number) in cubes {
        // Numbers of 16 bits have the whole ones up to here. What has the same name is too far to be mistaken.
        let name = place.map(|it| ((it.wrapping_add(2048) & 4095) - 2048) as f32);
        let mut slot = slot_of(*place) as usize & mask;
        let mut looked = 1;
        while table.get(slot).is_some_and(|it| it[0] != NO_CUBE) {
            slot = (slot + 1) & mask;
            looked += 1;
        }
        if let Some(it) = table.get_mut(slot) {
            *it = [name[0], name[1], name[2], *number as f32 - 2048.0];
        }
        longest = longest.max(looked);
    }
    (table, longest)
}

/// The same as in `prepared.wgsl`.
fn slot_of(place: [i32; 3]) -> u32 {
    let [x, y, z] = place.map(i32::cast_unsigned);
    let mixed =
        x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ z.wrapping_mul(0xcb1a_b31f);
    let mixed = (mixed ^ mixed >> 13).wrapping_mul(0x5bd1_e995);
    mixed ^ mixed >> 15
}

fn words(all: &[u32]) -> Vec<u8> {
    all.iter().flat_map(|it| it.to_le_bytes()).collect()
}

fn create(device: &wgpu::Device, contents: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let label = Some("prepared light");
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
}
