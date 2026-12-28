use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};

use forja_schema::Projection;
use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::Frame;
use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::things::Thing;
use crate::view::{Stage, Views, WorldView};

/// Boxes around the camera, each one twice as large as the one before, as in `around.wgsl`.
pub(crate) const LEVELS: usize = 5;
/// Metres of a side of the cells of the smallest box.
const FINEST: f32 = 0.25;
/// Cells and probes along the sides of each box, and pixels of a side of the square of each probe,
/// as in `around.wgsl`.
const CELLS: [u32; 3] = [64, 32, 64];
const PROBES: [u32; 3] = [16, 8, 16];
const PROBE_SIDE: u32 = 8;
const CELLS_PER_PROBE: f32 = 4.0;
/// Cells of a side of the blocks that `world_fill.wgsl` writes together, and how many there are.
const BLOCK: f32 = 8.0;
const BLOCKS: [u32; 3] = [8, 4, 8];
/// Cells around a thing that know how far it is, as in `world.wgsl`.
const BAND: f32 = 4.0;
/// Jobs beside each other, as in `world_fill.wgsl`.
const JOBS_ACROSS: u32 = 256;
/// Most things: a cell keeps the place of its own in 16 bits, and the last is for none.
const MAX_THINGS: usize = 65_535;
const CELLS_PER_LEVEL: u64 = 64 * 32 * 64;
const BYTES_PER_CELL: u64 = 4;
const BYTES_PER_LIT: u64 = 12;

/// The light that arrives from all sides around the camera, in any scene: the sun, the sky and the
/// lamps, as things stop it and send it to each other. It keeps nothing of the pictures before, but
/// what did not change is not computed again.
pub(crate) struct World {
    /// Cells that know how far the nearest surface is, and the light that each one sends.
    cells: wgpu::Buffer,
    lit: wgpu::Buffer,
    /// What the probes know after the light bounced once, and after twice.
    probes: [wgpu::TextureView; 2],
    fill: Step,
    light_up: Step,
    bounce: Step,
    gather: Step,
    marks: RefCell<Marks>,
}

/// Numbers that change with what each box has, and with all the light.
#[derive(Default)]
struct Marks {
    levels: [Option<u64>; LEVELS],
    light: Option<u64>,
}

struct Step {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

/// What a step reads or writes.
#[derive(Clone, Copy)]
enum Kind {
    Read,
    Write,
    Picture,
}

/// A box around the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Level {
    corner: Vec3,
    cell: f32,
}

/// What `around.wgsl` reads: the boxes and the probes.
pub(crate) type Around = (wgpu::Buffer, wgpu::TextureView);

impl Step {
    fn new(
        device: &wgpu::Device,
        views: &Views,
        shader: &wgpu::ShaderModule,
        entry_point: &str,
        kinds: &[(u32, Kind)],
    ) -> Self {
        let entries: Vec<_> = kinds
            .iter()
            .map(|(binding, kind)| wgpu::BindGroupLayoutEntry {
                binding: *binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: match kind {
                    Kind::Read | Kind::Write => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage {
                            read_only: matches!(kind, Kind::Read),
                        },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    Kind::Picture => wgpu::BindingType::StorageTexture {
                        access: wgpu::StorageTextureAccess::WriteOnly,
                        format: LIGHT,
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                },
                count: None,
            })
            .collect();
        let label = Some(entry_point);
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label,
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label,
            bind_group_layouts: &[Some(&views.layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label,
            layout: Some(&pipeline_layout),
            module: shader,
            entry_point: label,
            compilation_options: Default::default(),
            cache: None,
        });
        Self { pipeline, layout }
    }

    fn run(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::ComputePass<'_>,
        view: &wgpu::BindGroup,
        resources: &[(u32, wgpu::BindingResource<'_>)],
        [x, y, z]: [u32; 3],
    ) {
        let entries: Vec<_> = resources
            .iter()
            .map(|(binding, resource)| wgpu::BindGroupEntry {
                binding: *binding,
                resource: resource.clone(),
            })
            .collect();
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world"),
            layout: &self.layout,
            entries: &entries,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &bindings, &[]);
        pass.dispatch_workgroups(x, y, z);
    }
}

impl World {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let compile = |label, source: &str| Stage::compile(device, label, source);
        let fill = concat!(
            include_str!("world.wgsl"),
            include_str!("things.wgsl"),
            include_str!("world_fill.wgsl")
        );
        let light = concat!(
            include_str!("world.wgsl"),
            include_str!("trace.wgsl"),
            include_str!("things.wgsl"),
            include_str!("world_light.wgsl")
        );
        let gather = concat!(
            include_str!("world.wgsl"),
            include_str!("trace.wgsl"),
            include_str!("things.wgsl"),
            include_str!("world_gather.wgsl")
        );
        let (fill, light, gather) =
            (compile("fill", fill), compile("light", light), compile("gather", gather));
        let step =
            |shader, name, kinds: &[(u32, Kind)]| Step::new(device, views, shader, name, kinds);
        use Kind::{Picture, Read, Write};
        let of_light = [(0, Read), (1, Read), (2, Read), (3, Write)];
        let buffer = |bytes: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("world"),
                size: CELLS_PER_LEVEL.saturating_mul(LEVELS as u64).saturating_mul(bytes),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            cells: buffer(BYTES_PER_CELL),
            lit: buffer(BYTES_PER_LIT),
            probes: [create_probes(device), create_probes(device)],
            fill: step(&fill, "fill", &[(0, Write), (1, Read), (2, Read), (3, Read)]),
            light_up: step(&light, "light_up", &of_light),
            bounce: step(&light, "bounce", &of_light),
            gather: step(&gather, "gather", &[(0, Read), (3, Read), (4, Picture)]),
            marks: RefCell::default(),
        }
    }

    pub(crate) fn forget(&self) {
        *self.marks.borrow_mut() = Marks::default();
    }

    /// Computes again what changed since the last picture. `fields` has the cells of the models.
    pub(crate) fn light(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        views: &Views,
        frame: &Frame,
        (things, fields): (Vec<Thing>, &wgpu::Buffer),
    ) -> Around {
        let levels = levels_around(frame);
        let numbers: Vec<f32> =
            levels.iter().flat_map(|it| it.corner.extend(it.cell).to_array()).collect();
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("levels"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let [once, twice] = &self.probes;
        let around = |probes: &wgpu::TextureView| (numbers.clone(), probes.clone());
        let view = WorldView::new(frame, levels.first().map_or(Vec3::ZERO, Level::middle));

        let mut things = things;
        things.retain(Thing::is_real);
        things.truncate(MAX_THINGS);
        let mut jobs = Vec::new();
        let mut light = DefaultHasher::new();
        view.mark(&mut light);
        let mut marks = self.marks.borrow_mut();
        for ((index, level), last) in (0_u32..).zip(&levels).zip(&mut marks.levels) {
            let mut hasher = DefaultHasher::new();
            level.corner.to_array().map(f32::to_bits).hash(&mut hasher);
            let mut found = Vec::new();
            for (place, thing) in (0_u32..).zip(&things) {
                let before = found.len();
                let blocks = level.blocks_of(thing.bounds);
                found.extend(blocks.map(|block| [place, block << 8 | index]));
                if found.len() > before {
                    (place, &thing.bytes).hash(&mut hasher);
                }
            }
            let mark = hasher.finish();
            mark.hash(&mut light);
            if *last != Some(mark) {
                *last = Some(mark);
                let bytes = CELLS_PER_LEVEL.saturating_mul(BYTES_PER_CELL);
                let start = bytes.saturating_mul(index.into());
                encoder.clear_buffer(&self.cells, start, Some(bytes));
                jobs.append(&mut found);
            }
        }
        let mark = light.finish();
        if marks.light == Some(mark) {
            return around(twice);
        }
        marks.light = Some(mark);

        let storage = |label, contents: &[u8]| {
            let usage = wgpu::BufferUsages::STORAGE;
            let label = Some(label);
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        // An empty buffer cannot be bound.
        let things: Vec<u8> = things.into_iter().flat_map(|it| it.bytes).collect();
        let things = if things.is_empty() { vec![0; 112] } else { things };
        let things = storage("things", &things);
        let [dark, lit_once] =
            views.bind_world(device, queue, view, [&around(twice), &around(once)]);
        let picture = wgpu::BindingResource::TextureView;
        let (cells, lit) = (self.cells.as_entire_binding(), self.lit.as_entire_binding());
        let (things, fields) = (things.as_entire_binding(), fields.as_entire_binding());
        let mut pass = encoder.begin_compute_pass(&Default::default());
        if !jobs.is_empty() {
            let count = u32::try_from(jobs.len()).unwrap_or(u32::MAX);
            let bytes: Vec<u8> =
                jobs.iter().flatten().flat_map(|number| number.to_le_bytes()).collect();
            let jobs = storage("jobs", &bytes);
            let resources = [
                (0, cells.clone()),
                (1, things.clone()),
                (2, fields.clone()),
                (3, jobs.as_entire_binding()),
            ];
            let groups = [count.min(JOBS_ACROSS), count.div_ceil(JOBS_ACROSS), 2];
            self.fill.run(device, &mut pass, &dark, &resources, groups);
        }
        let all = |[x, y, z]: [u32; 3], side: u32| {
            [x.div_ceil(side), y.div_ceil(side), z.div_ceil(side).saturating_mul(LEVELS as u32)]
        };
        let of_light = [(0, cells.clone()), (1, things), (2, fields), (3, lit.clone())];
        let of_probes = |target| [(0, cells.clone()), (3, lit.clone()), (4, picture(target))];
        self.light_up.run(device, &mut pass, &dark, &of_light, all(CELLS, 4));
        self.gather.run(device, &mut pass, &dark, &of_probes(once), all(PROBES, 1));
        self.bounce.run(device, &mut pass, &lit_once, &of_light, all(CELLS, 4));
        self.gather.run(device, &mut pass, &lit_once, &of_probes(twice), all(PROBES, 1));
        drop(pass);
        around(twice)
    }
}

impl Level {
    fn middle(&self) -> Vec3 {
        self.corner + Vec3::from(CELLS.map(|it| it as f32)) * (self.cell / 2.0)
    }

    /// The blocks that some cell near the box may need, or none when it is too small to matter.
    fn blocks_of(&self, [low, high]: [Vec3; 2]) -> impl Iterator<Item = u32> + use<> {
        let is_small = (high - low).max_element() < self.cell / 2.0;
        let at = |place: Vec3, more: f32| {
            (((place - self.corner) / self.cell + more) / BLOCK).floor().to_array()
        };
        let range = |low: f32, high: f32, count: u32| {
            if is_small || high < 0.0 {
                0..0
            } else {
                low.max(0.0) as u32..(high as u32).saturating_add(1).min(count)
            }
        };
        let ([x, y, z], [right, top, front]) = (at(low, -BAND), at(high, BAND));
        let [across, up, deep] = BLOCKS;
        let (x, y, z) = (range(x, right, across), range(y, top, up), range(z, front, deep));
        z.flat_map(move |z| {
            let x = x.clone();
            y.clone().flat_map(move |y| x.clone().map(move |x| x | y << 3 | z << 5))
        })
    }
}

/// The boxes around the camera, or around what it looks at when it has no perspective. They move by
/// whole probes of their own, so that each one is always at the same places of the scene.
fn levels_around(frame: &Frame) -> [Level; LEVELS] {
    let camera = &frame.camera;
    let middle = Vec3::from(match camera.projection {
        Projection::Perspective { .. } => camera.position,
        Projection::Orthographic { .. } => camera.target,
    });
    let mut cell = FINEST / 2.0;
    [(); LEVELS].map(|()| {
        cell *= 2.0;
        let gap = cell * CELLS_PER_PROBE;
        let middle = (middle / gap).round() * gap;
        Level { corner: middle - Vec3::from(CELLS.map(|it| it as f32)) * (cell / 2.0), cell }
    })
}

fn create_probes(device: &wgpu::Device) -> wgpu::TextureView {
    let [x, y, z] = PROBES;
    let width = x.saturating_mul(z).saturating_mul(PROBE_SIDE);
    let height = y.saturating_mul(PROBE_SIDE).saturating_mul(2).saturating_mul(LEVELS as u32);
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("probes"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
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
