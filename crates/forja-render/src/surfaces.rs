//! EXPERIMENT: surfaces with memory. See `surface.wgsl`. These variables change it:
//! `FORJA_SURFACES` is 0 for none, as without it, 1 for the memory, 2 for the light that it should end in
//! and 3 for that of the probes at half the pixels, which keeps nothing. `FORJA_MODEL` is `MODEL_LIGHT`;
//! `FORJA_PIECES` is how many are computed in a picture, `FORJA_PIXELS` how large each one is, and
//! `FORJA_AGAIN` how many of the 64 rays are traced again each time.
#![allow(clippy::arithmetic_side_effects, clippy::cast_possible_truncation)]
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::things::Thing;
use crate::view::{Stage, Views};
use crate::world::World;

/// As in `surface.wgsl`.
const PIECES: u64 = 65_536;
const PIECE_BYTES: u64 = 320;
const TABLE_WORDS: u64 = 16 + PIECES * 6;
const MOST_MOVED: usize = 32;
const MOST_MOVING: usize = 128;
/// Pictures after which what stopped has a memory: the cells know it by then.
const STOPPED: u32 = 15;

pub(crate) struct Memories {
    layout: wgpu::BindGroupLayout,
    want: wgpu::ComputePipeline,
    choose: wgpu::ComputePipeline,
    count_up: wgpu::ComputePipeline,
    refresh: wgpu::ComputePipeline,
    smooth: wgpu::ComputePipeline,
    show: wgpu::ComputePipeline,
    exact: wgpu::ComputePipeline,
    halve: wgpu::ComputePipeline,
    pub(crate) pieces: wgpu::Buffer,
    table: wgpu::Buffer,
    groups: wgpu::Buffer,
    picture: Cell<u32>,
    change: Cell<u32>,
    joined: wgpu::Buffer,
    is_empty: Cell<bool>,
    moved: RefCell<Vec<[Vec3; 2]>>,
    /// For how many pictures each thing has been as it is, with the box around it.
    ages: RefCell<HashMap<Vec<u8>, (u32, [Vec3; 2])>>,
}

/// What a picture needs before its views are made.
pub(crate) struct Begun {
    pub(crate) target: wgpu::TextureView,
    pub(crate) levels: wgpu::Buffer,
    things: wgpu::Buffer,
    fields: wgpu::Buffer,
}

pub(crate) fn setting(name: &str, usual: u32) -> u32 {
    std::env::var(name).ok().and_then(|it| it.parse().ok()).unwrap_or(usual)
}

impl Memories {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shared = concat!(
            include_str!("world.wgsl"),
            include_str!("trace.wgsl"),
            include_str!("things.wgsl")
        );
        // To try changes without building.
        let own =
            std::env::var("FORJA_SHADER").ok().and_then(|it| std::fs::read_to_string(it).ok());
        let own = own.unwrap_or_else(|| include_str!("surface.wgsl").to_string());
        let module = Stage::compile(device, "surface", &format!("{shared}{own}"));
        let buffer = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let storage = |read_only| wgpu::BufferBindingType::Storage { read_only };
        let texture = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("surface"),
            entries: &[
                buffer(0, storage(true)),
                buffer(1, storage(true)),
                buffer(2, storage(true)),
                buffer(3, storage(true)),
                buffer(4, storage(false)),
                buffer(5, storage(false)),
                buffer(6, wgpu::BufferBindingType::Uniform),
                texture(
                    7,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                texture(
                    8,
                    wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: LIGHT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("surface"),
            bind_group_layouts: &[Some(&views.layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let buffer = |size, more| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("surface"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC | more,
                mapped_at_creation: false,
            })
        };
        Self {
            want: pipeline("want"),
            choose: pipeline("choose"),
            count_up: pipeline("count_up"),
            refresh: pipeline("refresh"),
            smooth: pipeline("smooth_out"),
            show: pipeline("show"),
            exact: pipeline("exact"),
            halve: pipeline("halve"),
            layout,
            pieces: buffer(PIECES * PIECE_BYTES, wgpu::BufferUsages::STORAGE),
            table: buffer(TABLE_WORDS * 4, wgpu::BufferUsages::STORAGE),
            groups: buffer(12, wgpu::BufferUsages::INDIRECT),
            picture: Cell::new(16),
            change: Cell::new(1),
            joined: buffer(12, wgpu::BufferUsages::INDIRECT),
            is_empty: Cell::new(true),
            moved: RefCell::default(),
            ages: RefCell::default(),
        }
    }

    /// Says what the scene has in this picture.
    pub(crate) fn see(&self, things: &[Thing], is_alone: bool) {
        let mut ages = self.ages.borrow_mut();
        let first = if is_alone || self.is_empty.get() { STOPPED } else { 0 };
        *ages = things
            .iter()
            .map(|it| {
                let age = ages.get(&it.bytes).map_or(first, |(age, _)| age.saturating_add(1));
                (it.bytes.clone(), (age, it.bounds))
            })
            .collect();
    }

    fn moving(&self) -> Vec<[Vec3; 2]> {
        self.ages.borrow().values().filter(|it| it.0 < STOPPED).map(|it| it.1).collect()
    }

    pub(crate) fn forget(&self) {
        self.is_empty.set(true);
    }

    /// The counts of `Table`, from `urgent` to `before`.
    pub(crate) fn copy_stats(&self, encoder: &mut wgpu::CommandEncoder, to: &wgpu::Buffer) {
        encoder.copy_buffer_to_buffer(&self.table, 12, to, 0, 32);
    }

    pub(crate) fn begin(
        &self,
        device: &wgpu::Device,
        world: &World,
        (width, height): (u32, u32),
    ) -> Option<Begun> {
        if setting("FORJA_SURFACES", 0) == 0 {
            return None;
        }
        let mut latest = world.latest.borrow_mut();
        self.moved.borrow_mut().append(&mut latest.moved);
        let numbers: Vec<f32> = latest
            .levels
            .iter()
            .flat_map(|it| it.map_or([0.0; 4], |it| it.corner.extend(it.cell).to_array()))
            .collect();
        let levels = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("levels"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        Some(Begun {
            target: create_light(device, (width, height)),
            levels,
            things: latest.things.clone()?,
            fields: latest.fields.clone()?,
        })
    }

    pub(crate) fn compute(
        &self,
        (device, _queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        [of_cells, of_probes]: &[wgpu::BindGroup; 2],
        world: &World,
        (begun, depth, is_alone): (&Begun, &wgpu::Texture, bool),
        end_stage: impl Fn(&mut wgpu::CommandEncoder, &'static str),
    ) {
        let picture = self.picture.get().wrapping_add(1);
        self.picture.set(picture);
        let is_empty = self.is_empty.replace(false) || is_alone;
        if is_empty {
            encoder.clear_buffer(&self.table, 0, None);
        }
        // The counts of the last picture, but not how many pieces were seen.
        encoder.clear_buffer(&self.table, 0, Some(40));
        let moved = joined(std::mem::take(&mut *self.moved.borrow_mut()), MOST_MOVED);
        if std::mem::take(&mut world.latest.borrow_mut().is_new) || !moved.is_empty() {
            self.change.set(self.change.get().wrapping_add(1));
        }
        let most = if is_empty { 65_535 } else { setting("FORJA_PIECES", 1024) };
        let mut bytes: Vec<u8> = [picture, most, moved.len() as u32, world.latest.borrow().unready]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        bytes.extend((setting("FORJA_PIXELS", 24) as f32).to_le_bytes());
        bytes.extend(
            [u32::from(is_empty), setting("FORJA_AGAIN", 16), setting("FORJA_ENDLESS", 1)]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
        let moving = joined(self.moving(), MOST_MOVING);
        bytes.extend(
            [self.change.get(), moving.len() as u32, 0, 0].into_iter().flat_map(u32::to_le_bytes),
        );
        let mut boxes: Vec<f32> =
            moved.iter().flatten().flat_map(|it| it.extend(0.0).to_array()).collect();
        boxes.resize(MOST_MOVED * 8, 0.0);
        boxes.extend(
            moving
                .iter()
                .flat_map(|[low, high]| {
                    [*low - 0.02, *high + 0.02].map(|it| it.extend(0.0).to_array())
                })
                .flatten(),
        );
        boxes.resize((MOST_MOVED + MOST_MOVING) * 8, 0.0);
        bytes.extend(to_bytes(&boxes));
        let ask = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ask"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let [cells, lit] = world.buffers();
        let depths = depth.create_view(&Default::default());
        let resources = [
            cells.as_entire_binding(),
            begun.things.as_entire_binding(),
            begun.fields.as_entire_binding(),
            lit.as_entire_binding(),
            self.pieces.as_entire_binding(),
            self.table.as_entire_binding(),
            ask.as_entire_binding(),
            wgpu::BindingResource::TextureView(&depths),
            wgpu::BindingResource::TextureView(&begun.target),
        ];
        let entries: Vec<_> = (0..)
            .zip(resources)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let own = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surface"),
            layout: &self.layout,
            entries: &entries,
        });
        let (width, height) = (depth.width(), depth.height());
        let mut run = |encoder: &mut wgpu::CommandEncoder,
                       pipeline,
                       view,
                       groups: Result<[u32; 2], &wgpu::Buffer>| {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &own, &[]);
            match groups {
                Ok([x, y]) => pass.dispatch_workgroups(x, y, 1),
                Err(groups) => pass.dispatch_workgroups_indirect(groups, 0),
            }
        };
        if setting("FORJA_SURFACES", 0) == 2 {
            run(encoder, &self.exact, of_cells, Ok([width, height]));
            return;
        }
        if setting("FORJA_SURFACES", 0) == 3 {
            run(encoder, &self.halve, of_probes, Ok([width.div_ceil(8), height.div_ceil(8)]));
            end_stage(encoder, "half light");
            return;
        }
        let share = if is_empty { 8 } else { 16 };
        let asked = [width.div_ceil(share), height.div_ceil(share)];
        // To find which step fails.
        let last = setting("FORJA_STEPS", 9);
        if last < 1 {
            return;
        }
        // Two that want the same place at once have to ask again.
        for _ in 0..if is_empty { 4 } else { 1 } {
            run(encoder, &self.want, of_cells, Ok(asked));
        }
        end_stage(encoder, "surfaces: find");
        if last < 2 {
            return;
        }
        run(encoder, &self.choose, of_cells, Ok([(PIECES / 64) as u32, 1]));
        run(encoder, &self.count_up, of_cells, Ok([1, 1]));
        encoder.copy_buffer_to_buffer(&self.table, 0, &self.groups, 0, 12);
        encoder.copy_buffer_to_buffer(&self.table, 48, &self.joined, 0, 12);
        end_stage(encoder, "surfaces: choose");
        if last < 3 {
            return;
        }
        run(encoder, &self.refresh, of_cells, Err(&self.groups));
        end_stage(encoder, "surfaces: rays");
        if last < 4 {
            return;
        }
        run(encoder, &self.smooth, of_cells, Err(&self.joined));
        end_stage(encoder, "surfaces: join");
        run(encoder, &self.show, of_cells, Ok([width.div_ceil(8), height.div_ceil(8)]));
        end_stage(encoder, "surfaces: show");
    }
}

/// At most `most` boxes around all of `boxes`.
fn joined(mut boxes: Vec<[Vec3; 2]>, most: usize) -> Vec<[Vec3; 2]> {
    boxes.sort_by(|a, b| a[0].x.total_cmp(&b[0].x));
    let share = boxes.len().div_ceil(most).max(1);
    let around = |all: &[[Vec3; 2]]| {
        let empty = [Vec3::INFINITY, Vec3::NEG_INFINITY];
        all.iter().fold(empty, |sum, it| [sum[0].min(it[0]), sum[1].max(it[1])])
    };
    boxes.chunks(share).map(around).collect()
}

fn create_light(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("remembered"),
        // Its right half has the normals.
        size: wgpu::Extent3d { width: width * 2, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LIGHT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
