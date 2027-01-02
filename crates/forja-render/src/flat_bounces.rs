//! The light that bounces across x and y in a flat level.
//!
//! What stops the light is drawn, already lit, in a small map around what the camera sees. Then radiance
//! cascades find the light that arrives at each place of it from four sides.

#![allow(
    clippy::arithmetic_side_effects,
    reason = "a map has a few hundred cells to each side, and never none"
)]

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash};

use forja_schema::{Camera, Projection};
use glam::{Vec2, Vec3, Vec3Swizzles};
use wgpu::util::DeviceExt;

use crate::Frame;
use crate::finish::create_pipeline;
use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::summed::ALL_LEVELS;
use crate::view::Stage;
use crate::world::Around;

/// Most cells along the height of what the camera sees.
const MOST_CELLS: f32 = 135.0;
/// Cells between two probes of the first cascade.
const SPACING: u32 = 2;
/// The last one looks as far as there is.
const MOST_CASCADES: u32 = 3;
/// Cells that every cascade divides evenly.
const BLOCK: u32 = 32;
/// What the map has beyond each side of what is seen, as a part of its height.
const BEYOND: f32 = 0.12;
/// Copies of the map, each with half the side.
const MAP_LEVELS: u32 = 6;

pub(crate) struct FlatBounces {
    halve: wgpu::RenderPipeline,
    cascade: wgpu::RenderPipeline,
    first: wgpu::RenderPipeline,
    shrink: wgpu::RenderPipeline,
    fill: wgpu::RenderPipeline,
    blend: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    kept: RefCell<Kept>,
}

/// Steps in which the work of a light is divided, of about the same length.
const STEPS: u32 = 4;

/// How many times the nearest light counts inside of things, up to all of it. What bounces off them again
/// has to be only that, or what is lit from outside would shine inside. What is seen changes smoothly.
/// The first is for the first bounce.
const NEAREST: (f32, f32) = (8.0, 1.0);

/// Seconds in which what is shown gets to a new light: eight pictures of 60 in a second.
const FADE: f32 = 8.0 / 60.0;

/// The light of a region, and the mark of what gave it.
#[derive(Clone)]
struct Light {
    region: Region,
    around: Around,
    mark: u64,
}

/// What goes on from one picture to the next.
#[derive(Default)]
struct Kept {
    newest: Option<Light>,
    /// What the last picture showed, while it turns into `newest`.
    shown: Option<Light>,
    /// What was shown when `newest` came, and how much of the way is done.
    before: Option<Light>,
    way: f32,
    tick: u64,
    job: Option<Job>,
}

/// A light that is half done.
struct Job {
    region: Region,
    mark: u64,
    step: u32,
    outer: Option<wgpu::Texture>,
    backs: Option<wgpu::Texture>,
    map: Option<wgpu::Texture>,
    once: Option<Around>,
}

/// What draws the things of a stage in a region, lit by a light.
pub(crate) type Draw<'a> =
    &'a dyn Fn(&Region, Stage, &Around, &mut wgpu::CommandEncoder) -> wgpu::Texture;

/// The part of a level whose light is computed.
#[derive(Clone, Copy)]
pub(crate) struct Region {
    /// Its corner at the top left, in metres.
    corner: Vec2,
    /// Metres that a cell measures.
    cell: f32,
    pub(crate) cells: (u32, u32),
    depth: f32,
}

impl Region {
    /// What `camera` sees in a picture of `size`, and a little around it. It moves by whole blocks, so
    /// that the light does not shake with the camera.
    pub(crate) fn new(camera: &Camera, size: (u32, u32)) -> Self {
        let (eye, target) = (Vec3::from(camera.position), Vec3::from(camera.target));
        let height = height_of(camera);
        let cell = height / (size.1 as f32).min(MOST_CELLS);
        let block = cell * BLOCK as f32;
        let seen = Vec2::new(height * size.0 as f32 / size.1 as f32, height);
        let blocks = ((seen + height * BEYOND * 2.0) / block).ceil() + 1.0;
        let middle = target.xy() * Vec2::new(1.0, -1.0);
        let first = ((middle - blocks * block / 2.0) / block).round() * block;
        let cells = |count: f32| (count as u32).saturating_mul(BLOCK);
        Self {
            corner: Vec2::new(first.x, -first.y),
            cell,
            cells: (cells(blocks.x), cells(blocks.y)),
            depth: eye.z,
        }
    }

    fn size(&self) -> Vec2 {
        Vec2::new(self.cells.0 as f32, self.cells.1 as f32) * self.cell
    }

    /// Whether some of what is `radius` metres or less from a point is in it.
    pub(crate) fn touches(&self, point: Vec2, radius: f32) -> bool {
        let half = self.size() / 2.0;
        let middle = self.corner + half * Vec2::new(1.0, -1.0);
        ((point - middle).abs() - half).max_element() <= radius
    }

    /// Whether it has all that `camera` sees in a picture of `size`.
    fn serves(&self, camera: &Camera, size: (u32, u32)) -> bool {
        let height = height_of(camera);
        let seen = Vec2::new(height * size.0 as f32 / size.1 as f32, height) / 2.0;
        let half = self.size() / 2.0;
        let middle = self.corner + half * Vec2::new(1.0, -1.0);
        let away = (Vec3::from(camera.target).xy() - middle).abs();
        (away + seen).cmple(half).all()
    }

    pub(crate) fn mark(&self, hasher: &mut DefaultHasher) {
        (self.corner.to_array().map(f32::to_bits), self.cell.to_bits(), self.cells).hash(hasher);
    }

    /// The same with half the cells to each side.
    fn coarse(&self) -> Self {
        let (width, height) = self.cells;
        Self { cell: self.cell * 2.0, cells: (width / 2, height / 2), ..*self }
    }

    fn cascades(&self) -> u32 {
        (self.cells.0 | self.cells.1).trailing_zeros().min(MOST_CASCADES)
    }

    /// What sees all of it from the front.
    pub(crate) fn camera(&self) -> Camera {
        let (width, height) = (self.cells.0 as f32 * self.cell, self.cells.1 as f32 * self.cell);
        let middle = self.corner + Vec2::new(width, -height) / 2.0;
        Camera {
            position: middle.extend(self.depth).into(),
            target: middle.extend(self.depth - 1.0).into(),
            projection: Projection::Orthographic { height },
        }
    }

    /// A much coarser one with four times its sides around it, to know what is beyond.
    pub(crate) fn outer(&self) -> Self {
        let size = Vec2::new(self.cells.0 as f32, -(self.cells.1 as f32)) * self.cell;
        Self {
            corner: self.corner - size * 1.5,
            cell: self.cell * 8.0,
            cells: (self.cells.0 / 2, self.cells.1 / 2),
            depth: self.depth,
        }
    }

    /// Where the light is, for `around.wgsl`. Before the first bounce there is none.
    fn numbers(&self, device: &wgpu::Device, is_dark: bool) -> wgpu::Buffer {
        let mut numbers = vec![0.0; ALL_LEVELS * 4];
        let (width, height) = self.probes();
        let gap = self.cell * SPACING as f32;
        let kind = if is_dark { -2.0 } else { -1.0 };
        let known = [self.corner.x, self.corner.y, gap, kind, width as f32, height as f32];
        numbers.iter_mut().zip(known).for_each(|(it, known)| *it = known);
        uniform(device, &numbers)
    }

    fn probes(&self) -> (u32, u32) {
        (self.cells.0 / SPACING, self.cells.1 / SPACING)
    }

    /// No light yet.
    fn dark(&self, device: &wgpu::Device) -> Around {
        (self.numbers(device, true), texture(device, (1, 1), 1).create_view(&Default::default()))
    }

    /// Where the things of a flat level are drawn.
    pub(crate) fn create_map(&self, device: &wgpu::Device) -> wgpu::Texture {
        texture(device, self.cells, MAP_LEVELS.min(self.cells.1.trailing_zeros() + 1))
    }
}

impl FlatBounces {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("flat_bounces.wgsl"));
        let pipeline = |name| create_pipeline(device, (&shader, name, &[]), LIGHT, (None, 1));
        Self {
            halve: pipeline("halve"),
            cascade: pipeline("cascade"),
            first: pipeline("first"),
            shrink: pipeline("shrink"),
            fill: pipeline("fill"),
            blend: pipeline("blend"),
            kept: RefCell::default(),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("flat bounces"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    /// The next light has nothing of those before.
    pub(crate) fn forget(&self) {
        self.kept.replace(Kept::default());
    }

    /// The light for what `camera` sees in a picture of `size`, and whether there was something to compute.
    /// What did not change since the last picture, as `mark` says, is kept. The rest is shared out
    /// between `spread` pictures. What is shown goes to each new light in [`FADE`], so that small things that
    /// cross the cells do not make it flicker.
    pub(crate) fn follow(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (frame, camera, size): (&Frame, &Camera, (u32, u32)),
        (region, mark, spread): (Region, u64, u32),
        draw: Draw<'_>,
    ) -> (Around, bool) {
        let mut kept = self.kept.borrow_mut();
        let kept = &mut *kept;
        let gone = frame.tick.saturating_sub(kept.tick) as f32 * frame.tick_seconds;
        kept.tick = frame.tick;
        if kept.shown.as_ref().is_some_and(|it| it.region.cell.to_bits() != region.cell.to_bits()) {
            *kept = Kept { tick: kept.tick, ..Kept::default() };
        }
        let serves = |it: &Light| it.region.serves(camera, size);
        let steps = if kept.newest.as_ref().is_some_and(serves) {
            STEPS.div_ceil(spread)
        } else {
            // Nothing that is there shows all that is seen, so it cannot wait.
            kept.newest = None;
            kept.job = None;
            STEPS
        };
        if kept.job.is_none() && kept.newest.as_ref().is_none_or(|it| it.mark != mark) {
            let (outer, backs, map, once) = (None, None, None, None);
            kept.job = Some(Job { region, mark, step: 0, outer, backs, map, once });
        }
        let has_work = kept.job.is_some();
        for _ in 0..steps {
            let Some(job) = kept.job.as_mut() else { break };
            if let Some(around) = self.go_on(device, encoder, frame, job, draw) {
                kept.newest = Some(Light { region: job.region, around, mark: job.mark });
                kept.job = None;
                kept.before.clone_from(&kept.shown);
                kept.way = 0.0;
            }
        }
        let Some(newest) = kept.newest.clone() else {
            return (region.dark(device), has_work);
        };
        kept.way += gone / FADE;
        // The first light, or one that is already there.
        let before = kept.before.take().filter(|_| kept.way < 0.999);
        let shown = before.as_ref().map_or(newest.clone(), |before| Light {
            around: self.between(device, encoder, (before, &newest), kept.way),
            ..newest
        });
        kept.before = before;
        kept.shown = Some(shown.clone());
        (shown.around, has_work)
    }

    /// Does the next step of a light, and returns it when it was the last one.
    fn go_on(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        job: &mut Job,
        draw: Draw<'_>,
    ) -> Option<Around> {
        let region = job.region;
        let mut map_of = |region: &Region, stage, light: &Around| {
            let map = draw(region, stage, light, encoder);
            self.halve(device, encoder, &map);
            Some(map)
        };
        // The light of the lamps alone bounces once with less detail, which nobody sees by itself. What is
        // beyond and what is behind only have that light.
        let coarse = region.coarse();
        match job.step {
            0 => {
                let dark = region.dark(device);
                job.outer = map_of(&region.outer(), Stage::Blockers, &dark);
                job.backs = map_of(&coarse, Stage::Backs, &dark);
                job.map = map_of(&coarse, Stage::Blockers, &dark);
            }
            2 => job.map = map_of(&region, Stage::Blockers, job.once.as_ref()?),
            step => {
                let maps = [job.map.as_ref()?, job.outer.as_ref()?, job.backs.as_ref()?];
                let of = if step == 1 { &coarse } else { &region };
                let nearest = if step == 1 { NEAREST.0 } else { NEAREST.1 };
                let light = self.light(device, encoder, (of, frame, nearest), maps);
                if step > 1 {
                    return Some(light);
                }
                job.once = Some(light);
            }
        }
        job.step = job.step.saturating_add(1);
        None
    }

    /// The light when it has gone some of the way from one to another, in the places of the second.
    fn between(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (from, to): (&Light, &Light),
        way: f32,
    ) -> Around {
        let probes = to.region.probes();
        let gap = to.region.cell * SPACING as f32;
        let moved = (to.region.corner - from.region.corner) / gap;
        let numbers =
            [probes.0 as f32, probes.1 as f32, 0.0, 0.0, moved.x.round(), -moved.y.round(), way];
        // As many as the shader has.
        let numbers: Vec<f32> = numbers.into_iter().chain([0.0; 13]).collect();
        let numbers = uniform(device, &numbers);
        let light = texture(device, (probes.0 * 2, probes.1 * 2), 1);
        let light = light.create_view(&Default::default());
        let bound = [
            (0, Bound::Buffer(&numbers)),
            (1, Bound::View(&to.around.1)),
            (2, Bound::View(&from.around.1)),
        ];
        self.step(device, encoder, &self.blend, &bound, &light);
        (to.around.0.clone(), light)
    }

    /// Makes the smaller copies of a map that was just drawn.
    fn halve(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        map: &wgpu::Texture,
    ) {
        for index in 1..map.mip_level_count() {
            let from = level(map, index - 1);
            self.step(device, encoder, &self.halve, &[(1, Bound::View(&from))], &level(map, index));
        }
    }

    /// The light that arrives at each place from what `map` has, which is already drawn.
    fn light(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (region, frame, nearest): (&Region, &Frame, f32),
        maps: [&wgpu::Texture; 3],
    ) -> Around {
        let [seen, around, behind] = maps.map(|it| it.width());
        // How many cells of the map each cell of the other two measures.
        let ratios = [seen * 4 / around, seen / behind];
        let [map, outer, backs] = maps.map(|it| it.create_view(&Default::default()));
        let seen = [(1, Bound::View(&map)), (4, Bound::View(&outer)), (5, Bound::View(&backs))];
        let sampler = (3, Bound::Sampler(&self.sampler));
        let probes = region.probes();
        let mut next = texture(device, (1, 1), 1).create_view(&Default::default());
        for index in (1..region.cascades()).rev() {
            let numbers = numbers(device, region, frame, (index, ratios, nearest));
            let target = texture(device, probes, 1).create_view(&Default::default());
            let bound = [(0, Bound::Buffer(&numbers)), (2, Bound::View(&next)), sampler];
            let bound = [&bound[..], &seen].concat();
            self.step(device, encoder, &self.cascade, &bound, &target);
            next = target;
        }
        let whole = (probes.0 * 2, probes.1 * 2);
        let sides = texture(device, whole, 5);
        let numbers = numbers(device, region, frame, (0, ratios, nearest));
        let bound = [(0, Bound::Buffer(&numbers)), (2, Bound::View(&next)), sampler];
        let bound = [&bound[..], &seen].concat();
        self.step(device, encoder, &self.first, &bound, &level(&sides, 0));
        for index in 1..5 {
            let from = level(&sides, index - 1);
            let bound = [(1, Bound::View(&from)), sampler];
            self.step(device, encoder, &self.shrink, &bound, &level(&sides, index));
        }
        let light = texture(device, whole, 1).create_view(&Default::default());
        let sides = sides.create_view(&Default::default());
        let filled = [(0, Bound::Buffer(&numbers)), (1, Bound::View(&sides)), sampler];
        self.step(device, encoder, &self.fill, &filled, &light);
        (region.numbers(device, false), light)
    }

    fn step(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        bound: &[(u32, Bound<'_>)],
        target: &wgpu::TextureView,
    ) {
        let entries: Vec<_> = bound
            .iter()
            .map(|(binding, it)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: match it {
                    Bound::Buffer(it) => it.as_entire_binding(),
                    Bound::View(it) => wgpu::BindingResource::TextureView(it),
                    Bound::Sampler(it) => wgpu::BindingResource::Sampler(it),
                },
            })
            .collect();
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("flat bounces"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flat bounces"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Metres that `camera` sees from the bottom to the top.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn height_of(camera: &Camera) -> f32 {
    match camera.projection {
        Projection::Orthographic { height } => height,
        Projection::Perspective { fov_degrees } => {
            let away = Vec3::from(camera.position).distance(Vec3::from(camera.target));
            (fov_degrees.to_radians() / 2.0).tan() * 2.0 * away
        }
    }
}

#[derive(Clone, Copy)]
enum Bound<'a> {
    Buffer(&'a wgpu::Buffer),
    View(&'a wgpu::TextureView),
    Sampler(&'a wgpu::Sampler),
}

fn numbers(
    device: &wgpu::Device,
    region: &Region,
    frame: &Frame,
    (cascade, [outer, backs], nearest): (u32, [u32; 2], f32),
) -> wgpu::Buffer {
    let even = [frame.sun.ambient; 3];
    let colors = frame.sky.as_ref().map_or(even, |sky| [sky.top, sky.horizon, sky.ground]);
    let mut bytes = to_bytes(&[region.cells.0 as f32, region.cells.1 as f32]);
    bytes.extend(cascade.to_le_bytes());
    bytes.extend((region.cascades() - 1).to_le_bytes());
    bytes.extend(to_bytes(&[SPACING as f32, outer as f32, backs.ilog2() as f32, nearest]));
    let has_sky = f32::from(u8::from(frame.sky.is_some()));
    for color in colors {
        bytes.extend(to_bytes(&Vec3::from(color).extend(has_sky).to_array()));
    }
    let usage = wgpu::BufferUsages::UNIFORM;
    let label = Some("flat bounces");
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents: &bytes, usage })
}

fn uniform(device: &wgpu::Device, numbers: &[f32]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("flat bounces"),
        contents: &to_bytes(numbers),
        usage: wgpu::BufferUsages::UNIFORM,
    })
}

pub(crate) fn level(texture: &wgpu::Texture, index: u32) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        base_mip_level: index,
        mip_level_count: Some(1),
        ..Default::default()
    })
}

fn texture(device: &wgpu::Device, (width, height): (u32, u32), levels: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("flat bounces"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LIGHT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}
