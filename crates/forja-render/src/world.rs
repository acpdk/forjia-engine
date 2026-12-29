use std::cell::{OnceCell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};

use forja_schema::Projection;
use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::Frame;
use crate::frame::to_bytes;
use crate::memory::Memory;
use crate::painter::LIGHT;
use crate::rounds::{Clock, Ramp, Round};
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
/// Parts in which the probes of a box are done, so that each step takes about as long as the others.
const SLICES: u32 = 4;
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
const BYTES_PER_LIT: u64 = 28;

/// The light that arrives from all sides around the camera, in any scene: the sun, the sky and the
/// lamps, as things stop it and send it to each other. What did not change is not computed again, and
/// what did is computed little by little while the light of before is seen. It ends as in a picture
/// alone.
pub(crate) struct World {
    /// Cells that know how far the nearest surface is, and the light that each one sends.
    cells: wgpu::Buffer,
    lit: wgpu::Buffer,
    /// What the probes know: the light that is shown, and the one that is computed.
    probes: [wgpu::TextureView; 2],
    /// Between the light that was shown and the new one, for one picture and for the next. Made when
    /// first needed, because a picture alone has none.
    between: OnceCell<[wgpu::TextureView; 2]>,
    blend: OnceCell<wgpu::ComputePipeline>,
    fill: Program,
    light_up: Program,
    bounce: Program,
    gather: Program,
    wipe: Program,
    memory: RefCell<Memory>,
    /// What the cells have now, for the surfaces that remember.
    pub(crate) latest: RefCell<Latest>,
    state: RefCell<State>,
}

#[derive(Default)]
pub(crate) struct Latest {
    pub(crate) things: Option<wgpu::Buffer>,
    pub(crate) fields: Option<wgpu::Buffer>,
    pub(crate) levels: [Option<Level>; LEVELS],
    /// One bit for each box whose cells moved and whose light is not computed yet.
    pub(crate) unready: u32,
    /// Whether something was computed since the surfaces looked.
    pub(crate) is_new: bool,
    /// What moved in the work that is done now, and in those that ended.
    going: Vec<[Vec3; 2]>,
    pub(crate) moved: Vec<[Vec3; 2]>,
}

impl World {
    pub(crate) fn buffers(&self) -> [&wgpu::Buffer; 2] {
        [&self.cells, &self.lit]
    }
}

#[derive(Default)]
struct State {
    /// What each box had in the last work that began.
    levels: [Option<Marks>; LEVELS],
    clock: Clock,
    work: Option<Work>,
    shown: Option<Shown>,
}

/// Numbers that change with what a box has.
#[derive(Clone, Copy, PartialEq)]
struct Marks {
    things: u64,
    /// With all that its light depends on: the lamps, the sky and the larger boxes, where its rays go
    /// on. The smaller ones do not count, so they may change without it.
    light: u64,
}

/// The light of one picture, while it is computed.
struct Work {
    round: Round<Step>,
    around: Boxes,
    /// Which of [`World::probes`] it writes.
    target: usize,
    dark: wgpu::BindGroup,
    lit_once: wgpu::BindGroup,
    lit_again: wgpu::BindGroup,
    things: wgpu::Buffer,
    fields: wgpu::Buffer,
    /// The blocks to write of each box that changed, and how many there are.
    blocks: [Option<(wgpu::Buffer, u32)>; LEVELS],
    wiped: [Option<(wgpu::Buffer, u32)>; LEVELS],
}

/// A job for a box, and which of the [`SLICES`] of its probes.
type Step = (Job, usize, u32);

/// What is done for each box, from the largest to the smallest.
#[derive(Clone, Copy, PartialEq)]
enum Job {
    Fill,
    LightUp,
    /// After the light bounced once.
    GatherOnce,
    Bounce,
    /// After it bounced twice.
    GatherAgain,
    BounceAgain,
    /// After three times, with what all those that follow would add.
    Gather,
}

/// What a box needs.
#[derive(Clone, Copy, PartialEq)]
enum Change {
    None,
    Light,
    /// Its things too.
    All,
}

/// The light that pictures show now.
struct Shown {
    around: Boxes,
    probes: usize,
    /// While it comes from the one before: how, and which of [`World::between`] is the last one.
    ramp: Option<(Ramp, usize)>,
}

/// The boxes around the camera, and the same for the shaders.
#[derive(Clone)]
struct Boxes {
    levels: [Level; LEVELS],
    numbers: wgpu::Buffer,
}

struct Program {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

/// What a step reads or writes.
#[derive(Clone, Copy)]
enum Kind {
    Read,
    Write,
    Picture,
    Number,
}

/// A box around the camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Level {
    pub(crate) corner: Vec3,
    pub(crate) cell: f32,
}

/// What `around.wgsl` reads: the boxes and the probes.
pub(crate) type Around = (wgpu::Buffer, wgpu::TextureView);

impl Program {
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
                    Kind::Number => wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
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
            include_str!("world_memory.wgsl"),
            include_str!("things.wgsl"),
            include_str!("world_light.wgsl")
        );
        let gather = concat!(
            include_str!("world.wgsl"),
            include_str!("trace.wgsl"),
            include_str!("world_memory.wgsl"),
            include_str!("things.wgsl"),
            include_str!("world_gather.wgsl")
        );
        let (fill, light, gather) =
            (compile("fill", fill), compile("light", light), compile("gather", gather));
        let step =
            |shader, name, kinds: &[(u32, Kind)]| Program::new(device, views, shader, name, kinds);
        use Kind::{Number, Picture, Read, Write};
        let of_light = [(0, Read), (1, Read), (2, Read), (3, Write), (5, Number), (6, Write)];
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
            between: OnceCell::new(),
            blend: OnceCell::new(),
            fill: step(&fill, "fill", &[(0, Write), (1, Read), (2, Read), (3, Read)]),
            light_up: step(&light, "light_up", &of_light),
            bounce: step(&light, "bounce", &of_light),
            gather: step(
                &gather,
                "gather",
                &[(0, Read), (3, Read), (4, Picture), (5, Number), (6, Write), (7, Read)],
            ),
            wipe: step(&fill, "wipe", &[(0, Write), (1, Read), (2, Read), (3, Read)]),
            latest: RefCell::default(),
            memory: RefCell::new(Memory::new(
                device,
                [create_probes(device), create_probes(device)],
            )),
            state: RefCell::default(),
        }
    }

    /// How many groups of cells were lit, probes sent rays, read their light again and changed,
    /// groups got what bounced, and probes ended, since the beginning.
    pub(crate) fn copy_stats(&self, encoder: &mut wgpu::CommandEncoder, to: &wgpu::Buffer) {
        let range = Memory::stats_range();
        encoder.copy_buffer_to_buffer(&self.memory.borrow().buffer, range.start, to, 0, 24);
    }

    pub(crate) fn forget(&self) {
        self.state.take();
        self.memory.borrow_mut().forget();
    }

    /// Computes the light of a picture, or what is due in it of the one that changed. With `is_alone`
    /// it has nothing of those before. `fields` has the cells of the models.
    pub(crate) fn light(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        views: &Views,
        (frame, is_alone): (&Frame, bool),
        (mut things, fields): (Vec<Thing>, &wgpu::Buffer),
    ) -> Around {
        things.retain(Thing::is_real);
        things.truncate(MAX_THINGS);
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let seconds = state.clock.since(frame.tick, frame.tick_seconds);
        let levels = levels_around(frame);
        // The largest box moves the least.
        let view = WorldView::new(frame, levels.last().map_or(Vec3::ZERO, Level::middle));
        let mut light = DefaultHasher::new();
        view.mark(&mut light);
        let marks = marks_of(&levels, light, &things);

        let is_near = |shown: &Shown| are_near(&shown.around.levels, &levels);
        let is_whole = is_alone || !state.shown.as_ref().is_some_and(is_near);
        if is_whole && state.work.take().is_some() {
            // Nobody knows how much of it was done.
            state.levels = Default::default();
            self.memory.borrow_mut().forget();
        }
        if state.work.is_none() && state.levels != marks.map(Some) {
            let target =
                state.shown.as_ref().map_or(0, |shown| 1_usize.saturating_sub(shown.probes));
            let old = std::mem::replace(&mut state.levels, marks.map(Some));
            let changes = std::array::from_fn(|index| {
                let (old, new) = (old.get(index).copied().flatten(), marks.get(index).copied());
                match new {
                    _ if old == new => Change::None,
                    _ if old.map(|it| it.things) == new.map(|it| it.things) => Change::Light,
                    _ => Change::All,
                }
            });
            encoder.clear_buffer(&self.memory.borrow().buffer, 5376 * 4, Some(40960 * 4));
            encoder.clear_buffer(&self.memory.borrow().buffer, 3_774_336 * 4, Some(20480 * 4));
            self.keep(encoder, target, &changes);
            state.work = Some(self.start(
                (device, queue),
                views,
                (levels, view, frame),
                (std::mem::take(&mut things), fields),
                (&changes, target),
            ));
        }
        if let Some(work) = &mut state.work {
            self.go_on(device, encoder, work, if is_whole { f32::INFINITY } else { seconds });
        }
        if let Some(work) = state.work.take_if(|work| work.round.is_over()) {
            let ramp = state.shown.as_ref().filter(|_| !is_whole);
            // The first step of the ramp reads what was shown until now, and writes in another.
            let ramp = ramp.map(|shown| {
                let last = shown.ramp.as_ref().map_or(0, |(_, last)| *last);
                (self.source_of(device, shown).clone(), shown.around.levels, last)
            });
            let mut shown = Shown { around: work.around, probes: work.target, ramp: None };
            if let Some((before, levels, last)) = ramp {
                let ramp = (Ramp::new(), last);
                self.blend(device, encoder, (&before, levels), (&mut shown, ramp, seconds));
            }
            state.shown = Some(shown);
        } else if let Some(shown) = &mut state.shown
            && let Some(ramp) = shown.ramp.take()
            && !is_whole
        {
            let before = self.between(device).get(ramp.1).cloned();
            if let Some(before) = before {
                let levels = shown.around.levels;
                self.blend(device, encoder, (&before, levels), (shown, ramp, seconds));
            }
        }
        let numbers = |shown: &Shown| shown.around.numbers.clone();
        let shown = state.shown.as_ref();
        shown.map_or_else(
            || views.no_world().clone(),
            |shown| (numbers(shown), self.source_of(device, shown).clone()),
        )
    }

    fn start(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        views: &Views,
        (levels, view, frame): ([Level; LEVELS], WorldView, &Frame),
        (things, fields): (Vec<Thing>, &wgpu::Buffer),
        (changes, target): (&[Change; LEVELS], usize),
    ) -> Work {
        let sky = view.mark_sky();
        let (due, things) = self.memory.borrow_mut().change(queue, (frame, sky, &levels), things);
        let things = &things[..];
        self.latest.borrow_mut().going.clone_from(&self.memory.borrow().moved);
        let numbers: Vec<f32> =
            levels.iter().flat_map(|it| it.corner.extend(it.cell).to_array()).collect();
        let buffer = |label, contents: &[u8], usage| {
            let label = Some(label);
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        let storage = wgpu::BufferUsages::STORAGE;
        let numbers = buffer("levels", &to_bytes(&numbers), wgpu::BufferUsages::UNIFORM);
        let [first, second] = &self.probes;
        let other = if target == 0 { second } else { first };
        let around = |probes: &wgpu::TextureView| (numbers.clone(), probes.clone());
        // What gathers the light reads none from the probes, and may not have there what it writes.
        let [dark, lit_once, lit_again] = views.bind_world(
            device,
            queue,
            view,
            [
                &around(other),
                &around(&self.memory.borrow().once),
                &around(&self.memory.borrow().again),
            ],
        );
        let blocks = std::array::from_fn(|index| {
            let level = levels.get(index).filter(|_| changes.get(index) == Some(&Change::All))?;
            let box_number = u32::try_from(index).unwrap_or(0);
            let of_thing = |(place, thing): (u32, &Thing)| {
                let due = due[index];
                let blocks = level.blocks_of(thing.bounds).filter(move |it| due[*it as usize]);
                blocks.map(move |block| [place, block << 8 | box_number])
            };
            let blocks: Vec<[u32; 2]> = (0..).zip(things).flat_map(of_thing).collect();
            let count = u32::try_from(blocks.len()).unwrap_or(u32::MAX);
            // An empty buffer cannot be bound.
            let blocks = if blocks.is_empty() { vec![[0; 2]] } else { blocks };
            let bytes: Vec<u8> = blocks.iter().flatten().flat_map(|it| it.to_le_bytes()).collect();
            Some((buffer("blocks", &bytes, storage), count))
        });
        let wiped = std::array::from_fn(|index| {
            let all = (0_u32..).zip(due[index]).filter(|it| it.1);
            let blocks: Vec<u8> = all
                .flat_map(|(block, _)| [0, block << 8 | index as u32])
                .flat_map(u32::to_le_bytes)
                .collect();
            let count = (blocks.len() / 8) as u32;
            (count > 0).then(|| (buffer("wiped", &blocks, storage), count))
        });
        let things: Vec<u8> = things.iter().flat_map(|it| it.bytes.iter().copied()).collect();
        let things = if things.is_empty() { vec![0; 112] } else { things };
        let jobs = [
            Job::Fill,
            Job::LightUp,
            Job::GatherOnce,
            Job::Bounce,
            Job::GatherAgain,
            Job::BounceAgain,
            Job::Gather,
        ];
        let steps = (0..LEVELS).rev().flat_map(|level| {
            jobs.into_iter().flat_map(move |job| {
                let slices = if matches!(job, Job::GatherOnce | Job::GatherAgain | Job::Gather) {
                    SLICES
                } else {
                    1
                };
                (0..slices).map(move |slice| (job, level, slice))
            })
        });
        let is_needed = |(job, level, _): &Step| match changes.get(*level) {
            Some(Change::All) => true,
            Some(Change::Light) => *job != Job::Fill,
            _ => false,
        };
        Work {
            round: Round::new(steps.filter(is_needed).collect()),
            around: Boxes { levels, numbers },
            target,
            dark,
            lit_once,
            lit_again,
            things: buffer("things", &things, storage),
            fields: fields.clone(),
            blocks,
            wiped,
        }
    }

    /// Copies the light of the boxes that did not change to where the rest of the new one goes.
    fn keep(&self, encoder: &mut wgpu::CommandEncoder, target: usize, changes: &[Change; LEVELS]) {
        let [first, second] = &self.probes;
        let (to, from) = if target == 0 { (first, second) } else { (second, first) };
        let size = from.texture().size();
        let height = size.height.div_ceil(LEVELS as u32);
        for (level, _) in (0_u32..).zip(changes) {
            let origin = wgpu::Origin3d { y: level.saturating_mul(height), ..Default::default() };
            let rows = |texture| wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin,
                aspect: wgpu::TextureAspect::All,
            };
            let size = wgpu::Extent3d { height, ..size };
            encoder.copy_texture_to_texture(rows(from.texture()), rows(to.texture()), size);
        }
    }

    /// Does the steps of `work` that are due.
    fn go_on(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        work: &mut Work,
        seconds: f32,
    ) {
        let steps = work.round.next(seconds);
        let mut latest = self.latest.borrow_mut();
        latest.is_new = true;
        latest.things = Some(work.things.clone());
        latest.fields = Some(work.fields.clone());
        for (job, level, _) in &steps {
            let new = work.around.levels.get(*level).copied();
            if let Some(old) = latest.levels.get_mut(*level) {
                if *job == Job::Fill && *old != new {
                    *old = new;
                    latest.unready |= 1 << level;
                }
            }
            // Until then it has the new light that comes straight with the old one that bounced.
            if *job == Job::LightUp {
                latest.unready |= 1 << level;
            }
            if *job == Job::BounceAgain {
                latest.unready &= !(1 << level);
            }
        }
        if work.round.is_over() {
            let moved = std::mem::take(&mut latest.going);
            latest.moved.extend(moved);
        }
        drop(latest);
        let memory = self.memory.borrow();
        let (cells, lit) = (self.cells.as_entire_binding(), self.lit.as_entire_binding());
        let (things, fields) = (work.things.as_entire_binding(), work.fields.as_entire_binding());
        let Some(probes) = self.probes.get(work.target) else { return };
        let mut pass = encoder.begin_compute_pass(&Default::default());
        let [across, up, deep] = PROBES;
        let deep = deep / SLICES;
        for (job, level, slice) in steps {
            let number = u32::try_from(level).unwrap_or(0);
            let pass_number = match job {
                Job::Gather | Job::BounceAgain => 1,
                Job::GatherAgain => 2,
                _ => 0,
            };
            let number = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("box"),
                contents: &[number, slice.saturating_mul(deep), pass_number, 0]
                    .map(u32::to_le_bytes)
                    .concat(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let number = (5, number.as_entire_binding());
            let of_light = || {
                let [things, fields] = [&things, &fields].map(Clone::clone);
                [
                    (0, cells.clone()),
                    (1, things),
                    (2, fields),
                    (3, lit.clone()),
                    number.clone(),
                    (6, memory.buffer.as_entire_binding()),
                ]
            };
            let of_probes = || {
                let written = wgpu::BindingResource::TextureView(match job {
                    Job::Gather => probes,
                    Job::GatherAgain => &memory.again,
                    _ => &memory.once,
                });
                [
                    (0, cells.clone()),
                    (3, lit.clone()),
                    (4, written),
                    number.clone(),
                    (6, memory.buffer.as_entire_binding()),
                    (7, memory.mixing.as_entire_binding()),
                ]
            };
            let pass = &mut pass;
            match job {
                Job::Fill => {
                    if let Some(Some((wiped, count))) = work.wiped.get(level) {
                        let resources = [
                            (0, cells.clone()),
                            (1, things.clone()),
                            (2, fields.clone()),
                            (3, wiped.as_entire_binding()),
                        ];
                        self.wipe.run(device, pass, &work.dark, &resources, [*count, 1, 2]);
                    }
                    let Some(Some((blocks, count))) = work.blocks.get(level) else { continue };
                    let resources = [
                        (0, cells.clone()),
                        (1, things.clone()),
                        (2, fields.clone()),
                        (3, blocks.as_entire_binding()),
                    ];
                    let groups = [(*count).min(JOBS_ACROSS), count.div_ceil(JOBS_ACROSS), 2];
                    self.fill.run(device, pass, &work.dark, &resources, groups);
                }
                Job::LightUp => {
                    let groups = CELLS.map(|it| it.div_ceil(4));
                    self.light_up.run(device, pass, &work.dark, &of_light(), groups);
                }
                Job::Bounce => {
                    let groups = CELLS.map(|it| it.div_ceil(4));
                    self.bounce.run(device, pass, &work.lit_once, &of_light(), groups);
                }
                Job::BounceAgain => {
                    let groups = CELLS.map(|it| it.div_ceil(4));
                    self.bounce.run(device, pass, &work.lit_again, &of_light(), groups);
                }
                Job::GatherOnce | Job::GatherAgain | Job::Gather => {
                    self.gather.run(device, pass, &work.dark, &of_probes(), [across, up, deep]);
                }
            }
        }
    }

    fn between(&self, device: &wgpu::Device) -> &[wgpu::TextureView; 2] {
        self.between.get_or_init(|| [create_probes(device), create_probes(device)])
    }

    /// What pictures read now.
    fn source_of(&self, device: &wgpu::Device, shown: &Shown) -> &wgpu::TextureView {
        let [first, second] = match shown.ramp {
            Some(_) => self.between(device),
            None => &self.probes,
        };
        let place = shown.ramp.as_ref().map_or(shown.probes, |(_, place)| *place);
        if place == 0 { first } else { second }
    }

    /// Goes on from the light `before`, whose boxes were `levels`, to the one of `shown`.
    fn blend(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (before, levels): (&wgpu::TextureView, [Level; LEVELS]),
        (shown, (mut ramp, last), seconds): (&mut Shown, (Ramp, usize), f32),
    ) {
        let share = ramp.next(seconds);
        if share >= 1.0 {
            return;
        }
        let after = self.source_of(device, shown).clone();
        shown.ramp = Some((ramp, 1_usize.saturating_sub(last)));
        let steps = shown.around.levels.iter().zip(&levels).flat_map(|(now, before)| {
            let step = (now.corner - before.corner) / (now.cell * CELLS_PER_PROBE);
            step.round().extend(0.0).to_array().map(|it| (it as i32).to_le_bytes())
        });
        let mut bytes = steps.flatten().collect::<Vec<u8>>();
        bytes.extend(to_bytes(&[share, 0.0, 0.0, 0.0]));
        let change = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("blend"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let pipeline = self.blend.get_or_init(|| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("blend"),
                layout: None,
                module: &device.create_shader_module(wgpu::include_wgsl!("world_blend.wgsl")),
                entry_point: None,
                compilation_options: Default::default(),
                cache: None,
            })
        });
        let views = [before, &after, self.source_of(device, shown)];
        let mut entries: Vec<_> = (0..)
            .zip(views)
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            })
            .collect();
        entries.push(wgpu::BindGroupEntry { binding: 3, resource: change.as_entire_binding() });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blend"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        let size = before.texture().size();
        pass.dispatch_workgroups(size.width / PROBE_SIDE, size.height / PROBE_SIDE, 1);
    }
}

/// What each box has, with the `light` that is the same for all.
fn marks_of(
    levels: &[Level; LEVELS],
    mut light: DefaultHasher,
    things: &[Thing],
) -> [Marks; LEVELS] {
    let mut marks = levels.map(|level| Marks { things: level.mark(things), light: 0 });
    for mark in marks.iter_mut().rev() {
        mark.things.hash(&mut light);
        mark.light = light.finish();
    }
    marks
}

/// Whether the camera is still well inside the middle box. Farther than that nothing of the light
/// before is of use, as when a picture shows another place.
fn are_near(before: &[Level; LEVELS], now: &[Level; LEVELS]) -> bool {
    let [_, _, before, ..] = before;
    let [_, _, now, ..] = now;
    let step = (now.corner - before.corner).abs().max_element();
    step <= now.cell * CELLS.map(|it| it as f32).into_iter().fold(0.0, f32::max) / 4.0
}

impl Level {
    /// A number that changes with what is in it.
    fn mark(&self, things: &[Thing]) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.corner.to_array().map(f32::to_bits).hash(&mut hasher);
        for (place, thing) in (0_u32..).zip(things) {
            if self.blocks_of(thing.bounds).next().is_some() {
                (place, &thing.bytes).hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    fn middle(&self) -> Vec3 {
        self.corner + Vec3::from(CELLS.map(|it| it as f32)) * (self.cell / 2.0)
    }

    pub(crate) fn has(&self, [low, high]: [Vec3; 2]) -> bool {
        let far = self.corner + Vec3::from(CELLS.map(|it| it as f32)) * self.cell;
        low.cmpgt(self.corner + self.cell * 2.0).all() && high.cmplt(far - self.cell * 2.0).all()
    }

    /// The blocks that some cell near the box may need, or none when it is too small to matter.
    pub(crate) fn blocks_of(&self, [low, high]: [Vec3; 2]) -> impl Iterator<Item = u32> + use<> {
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
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}

#[cfg(test)]
mod tests {
    use forja_schema::{Camera, Shape};
    use glam::Quat;

    use super::*;
    use crate::Item;

    /// Which boxes need new light when the camera goes from one place to another, and a thing of
    /// this size with it.
    fn changed(from: Vec3, to: Vec3, side: f32) -> [bool; LEVELS] {
        let [before, now] = [from, to].map(|place| {
            let projection = Projection::Perspective { fov_degrees: 60.0 };
            let target = (place + Vec3::X).into();
            let frame = Frame::new(Camera { position: place.into(), target, projection }, [0.0; 3]);
            let item = Item {
                id: 0,
                shape: Shape::Box,
                position: place.into(),
                rotation: Quat::IDENTITY.to_array(),
                size: [side; 3],
                color: [0.5; 3],
            };
            marks_of(&levels_around(&frame), DefaultHasher::new(), &[Thing::of_shape(&item)])
        });
        std::array::from_fn(|index| before.get(index) != now.get(index))
    }

    #[test]
    fn what_changes_near_the_camera_leaves_the_light_of_the_larger_boxes() {
        let start = Vec3::splat(0.1);
        assert_eq!(changed(start, start, 1.0), [false; LEVELS]);
        // The camera goes to the next metre, with nothing large enough to be in any box.
        assert_eq!(changed(start, start + Vec3::X * 0.5, 0.01), [true, false, false, false, false]);
        // A thing of 30 centimetres moves, and then one of 3 metres.
        let step = start + Vec3::X * 0.1;
        assert_eq!(changed(start, step, 0.3), [true, true, false, false, false]);
        assert_eq!(changed(start, step, 3.0), [true; LEVELS]);
    }
}
