//! The light that bounces across x and y in a flat level.
//!
//! What stops the light is drawn, already lit, in a small map around what the camera sees. Then radiance
//! cascades find the light that arrives at each place of it from four sides.

#![allow(
    clippy::arithmetic_side_effects,
    reason = "a map has a few hundred cells to each side, and never none"
)]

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
    sampler: wgpu::Sampler,
}

/// How many times the nearest light counts inside of things, up to all of it. What bounces off them again
/// has to be only that, or what is lit from outside would shine inside. What is seen changes smoothly.
/// The first is for the first bounce.
const NEAREST: (f32, f32) = (8.0, 1.0);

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
        let pipeline = |name| create_pipeline(device, (&shader, name, &[]), LIGHT, None);
        Self {
            halve: pipeline("halve"),
            cascade: pipeline("cascade"),
            first: pipeline("first"),
            shrink: pipeline("shrink"),
            fill: pipeline("fill"),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("flat bounces"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    /// The light of a region, whose things `draw` draws.
    pub(crate) fn bounce(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (frame, region): (&Frame, &Region),
        draw: Draw<'_>,
    ) -> Around {
        let mut map_of = |region: &Region, stage, light: &Around| {
            let map = draw(region, stage, light, encoder);
            self.halve(device, encoder, &map);
            map
        };
        // The light of the lamps alone bounces once with less detail, which nobody sees by itself. What is
        // beyond and what is behind only have that light.
        let (dark, coarse) = (region.dark(device), region.coarse());
        let outer = map_of(&region.outer(), Stage::Blockers, &dark);
        let backs = map_of(&coarse, Stage::Backs, &dark);
        let map = map_of(&coarse, Stage::Blockers, &dark);
        let (first, second) = NEAREST;
        let maps = [&map, &outer, &backs];
        let once = self.light(device, encoder, (&coarse, frame, first), maps);
        let map = draw(region, Stage::Blockers, &once, encoder);
        self.halve(device, encoder, &map);
        self.light(device, encoder, (region, frame, second), [&map, &outer, &backs])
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
