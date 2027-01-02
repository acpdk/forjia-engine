use std::cell::{OnceCell, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};

use forja_schema::Projection;
use glam::{Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::Frame;
use crate::device::Device;
use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::rounds::{Clock, Ramp, Round};
use crate::summed::ALL_LEVELS;
use crate::things::Thing;
use crate::touched::only_in_one;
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
const BYTES_PER_LIT: u64 = 12;
/// Two numbers for each ray of a probe and two for the probe, as in `world_gather.wgsl`.
const BYTES_PER_PROBE: u64 = 129 * 8;
/// Most places with changed things that each ray is compared with. With more, all rays go again.
const MOST_TOUCHED: usize = 32;

/// The light that arrives from all sides around the camera, in any scene: the sun, the sky and the
/// lamps, as things stop it and send it to each other. What did not change is not computed again, and
/// what did is computed little by little while the light of before is seen. It ends as in a picture
/// alone.
pub(crate) struct World {
    /// Cells that know how far the nearest surface is, and the light that each one sends.
    cells: wgpu::Buffer,
    lit: wgpu::Buffer,
    /// What each ray of the probes met. It stays while nothing in its way changes.
    met: wgpu::Buffer,
    /// What the probes know: the light that is shown, and the one that is computed.
    probes: [wgpu::TextureView; 2],
    /// Between the light that was shown and the new one, for one picture and for the next. Made when
    /// first needed, because a picture alone has none.
    between: OnceCell<[wgpu::TextureView; 2]>,
    blend: OnceCell<wgpu::ComputePipeline>,
    fill: Program,
    light_up: Program,
    bounce: Program,
    send: Program,
    gather: Program,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// What each box had in the last work that began.
    levels: [Option<Marks>; LEVELS],
    /// The boxes and the things of that work, by the numbers that say all of each thing.
    sent: Option<([Level; LEVELS], Vec<Bounds>)>,
    clock: Clock,
    work: Option<Work>,
    shown: Option<Shown>,
}

/// Numbers that change with what a box has.
#[derive(Clone, Copy, PartialEq)]
struct Marks {
    things: u64,
    /// With the things of the larger boxes, where its rays go on.
    rays: u64,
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
    things: wgpu::Buffer,
    fields: wgpu::Buffer,
    /// The blocks to write of each box that changed, and how many there are.
    blocks: [Option<(wgpu::Buffer, u32)>; LEVELS],
    /// The places that changed, and how many there are from each box on.
    touched: wgpu::Buffer,
    counts: [u32; LEVELS],
}

/// A thing by the number that says all of it, and the box around it.
type Bounds = (u64, [Vec3; 2]);

/// A job for a box, and which of the [`SLICES`] of its probes.
type Step = (Job, usize, u32);

/// What is done for each box, from the largest to the smallest.
#[derive(Clone, Copy, PartialEq)]
enum Job {
    Fill,
    LightUp,
    /// Finds what the rays of the probes meet.
    Send,
    /// After the light bounced once.
    GatherOnce,
    Bounce,
    /// After it bounced twice.
    Gather,
}

/// What a box needs.
#[derive(Clone, Copy, PartialEq)]
enum Change {
    None,
    Light,
    /// Its light, and what its rays meet in the larger ones.
    Rays,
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
struct Level {
    corner: Vec3,
    cell: f32,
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
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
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
            |shader, name, kinds: &[(u32, Kind)]| Program::new(device, views, shader, name, kinds);
        use Kind::{Number, Picture, Read, Write};
        let of_light = [(0, Read), (1, Read), (2, Read), (3, Write), (5, Number)];
        let buffer = |bytes: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("world"),
                size: CELLS_PER_LEVEL.saturating_mul(LEVELS as u64).saturating_mul(bytes),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let probes = PROBES.into_iter().map(u64::from).fold(LEVELS as u64, u64::saturating_mul);
        let met = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rays"),
            size: probes.saturating_mul(BYTES_PER_PROBE),
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        Self {
            cells: buffer(BYTES_PER_CELL),
            lit: buffer(BYTES_PER_LIT),
            met,
            probes: [create_probes(device), create_probes(device)],
            between: OnceCell::new(),
            blend: OnceCell::new(),
            fill: step(&fill, "fill", &[(0, Write), (1, Read), (2, Read), (3, Read)]),
            light_up: step(&light, "light_up", &of_light),
            bounce: step(&light, "bounce", &of_light),
            send: step(
                &gather,
                "send",
                &[(0, Read), (3, Read), (5, Number), (6, Write), (7, Read)],
            ),
            gather: step(&gather, "gather", &[(3, Read), (4, Picture), (5, Number), (6, Write)]),
            state: RefCell::default(),
        }
    }

    /// Whether some light is not computed yet.
    pub(crate) fn is_working(&self) -> bool {
        self.state.borrow().work.is_some()
    }

    pub(crate) fn forget(&self) {
        self.state.take();
    }

    /// Computes the light of a picture, or what is due in it of the one that changed. With `is_alone`
    /// it has nothing of those before, and `spread` is that of the quality. `fields` has the cells of the models.
    pub(crate) fn light(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        views: &Views,
        (frame, is_alone, spread): (&Frame, bool, u32),
        (mut things, fields): (Vec<Thing>, &wgpu::Buffer),
    ) -> Around {
        things.retain(Thing::is_real);
        things.truncate(MAX_THINGS);
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        // With its work shared out among more pictures, the light arrives as many times later.
        let seconds = state.clock.since(frame.tick, frame.tick_seconds) / spread.max(1) as f32;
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
            state.sent = None;
        }
        if state.work.is_none() && state.levels != marks.map(Some) {
            let target =
                state.shown.as_ref().map_or(0, |shown| 1_usize.saturating_sub(shown.probes));
            let old = std::mem::replace(&mut state.levels, marks.map(Some));
            let changes = std::array::from_fn(|index| {
                let (old, new) = (old.get(index).copied().flatten(), marks.get(index).copied());
                match new {
                    _ if old == new => Change::None,
                    _ if old.map(|it| it.rays) == new.map(|it| it.rays) => Change::Light,
                    _ if old.map(|it| it.things) == new.map(|it| it.things) => Change::Rays,
                    _ => Change::All,
                }
            });
            self.keep(encoder, target, &changes);
            let mut now: Vec<_> = things.iter().map(|it| (mark_of(it), it.bounds)).collect();
            now.sort_unstable_by_key(|(mark, _)| *mark);
            let touched = touched_since(state.sent.as_ref(), &levels, &now);
            state.sent = Some((levels, now));
            state.work = Some(self.start(
                (device, queue),
                views,
                (levels, view),
                (&things, fields),
                (&changes, target),
                touched,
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
        (levels, view): ([Level; LEVELS], WorldView),
        (things, fields): (&[Thing], &wgpu::Buffer),
        (changes, target): (&[Change; LEVELS], usize),
        (touched, counts): (Vec<[Vec4; 2]>, [u32; LEVELS]),
    ) -> Work {
        let mut numbers: Vec<f32> =
            levels.iter().flat_map(|it| it.corner.extend(it.cell).to_array()).collect();
        numbers.resize(ALL_LEVELS.saturating_mul(4), 0.0);
        let buffer = |label, contents: &[u8], usage| {
            let label = Some(label);
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        let storage = wgpu::BufferUsages::STORAGE;
        let numbers = buffer("levels", &to_bytes(&numbers), wgpu::BufferUsages::UNIFORM);
        let [first, second] = &self.probes;
        let (written, other) = if target == 0 { (first, second) } else { (second, first) };
        let around = |probes: &wgpu::TextureView| (numbers.clone(), probes.clone());
        // What gathers the light reads none from the probes, and may not have there what it writes.
        let [dark, lit_once] =
            views.bind_world(device, queue, view, [&around(other), &around(written)]);
        let blocks = std::array::from_fn(|index| {
            let level = levels.get(index).filter(|_| changes.get(index) == Some(&Change::All))?;
            let box_number = u32::try_from(index).unwrap_or(0);
            let of_thing = |(place, thing): (u32, &Thing)| {
                level.blocks_of(thing.bounds).map(move |block| [place, block << 8 | box_number])
            };
            let blocks: Vec<[u32; 2]> = (0..).zip(things).flat_map(of_thing).collect();
            let count = u32::try_from(blocks.len()).unwrap_or(u32::MAX);
            // An empty buffer cannot be bound.
            let blocks = if blocks.is_empty() { vec![[0; 2]] } else { blocks };
            let bytes: Vec<u8> = blocks.iter().flatten().flat_map(|it| it.to_le_bytes()).collect();
            Some((buffer("blocks", &bytes, storage), count))
        });
        let things: Vec<u8> = things.iter().flat_map(|it| it.bytes.iter().copied()).collect();
        let things = if things.is_empty() { vec![0; 112] } else { things };
        let touched = if touched.is_empty() { vec![[Vec4::ZERO; 2]] } else { touched };
        let touched: Vec<f32> = touched.iter().flatten().flat_map(Vec4::to_array).collect();
        let touched = to_bytes(&touched);
        let jobs = [Job::Fill, Job::LightUp, Job::Send, Job::GatherOnce, Job::Bounce, Job::Gather];
        let steps = (0..LEVELS).rev().flat_map(|level| {
            jobs.into_iter().flat_map(move |job| {
                let slices = if matches!(job, Job::Send | Job::GatherOnce | Job::Gather) {
                    SLICES
                } else {
                    1
                };
                (0..slices).map(move |slice| (job, level, slice))
            })
        });
        let is_needed = |(job, level, _): &Step| match changes.get(*level) {
            Some(Change::All) => true,
            Some(Change::Rays) => *job != Job::Fill,
            Some(Change::Light) => !matches!(job, Job::Fill | Job::Send),
            _ => false,
        };
        Work {
            round: Round::new(steps.filter(is_needed).collect()),
            around: Boxes { levels, numbers },
            target,
            dark,
            lit_once,
            things: buffer("things", &things, storage),
            fields: fields.clone(),
            blocks,
            touched: buffer("touched", &touched, storage),
            counts,
        }
    }

    /// Copies the light of the boxes that did not change to where the rest of the new one goes.
    fn keep(&self, encoder: &mut wgpu::CommandEncoder, target: usize, changes: &[Change; LEVELS]) {
        let [first, second] = &self.probes;
        let (to, from) = if target == 0 { (first, second) } else { (second, first) };
        let size = from.texture().size();
        let height = size.height.div_ceil(LEVELS as u32);
        for (level, _) in (0_u32..).zip(changes).filter(|(_, it)| **it == Change::None) {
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
        for (_, level, _) in steps.iter().filter(|(job, ..)| *job == Job::Fill) {
            let bytes = CELLS_PER_LEVEL.saturating_mul(BYTES_PER_CELL);
            encoder.clear_buffer(&self.cells, bytes.saturating_mul(*level as u64), Some(bytes));
        }
        let (cells, lit) = (self.cells.as_entire_binding(), self.lit.as_entire_binding());
        let met = self.met.as_entire_binding();
        let (things, fields) = (work.things.as_entire_binding(), work.fields.as_entire_binding());
        let Some(probes) = self.probes.get(work.target) else { return };
        let mut pass = encoder.begin_compute_pass(&Default::default());
        let [across, up, deep] = PROBES;
        let deep = deep / SLICES;
        for (job, level, slice) in steps {
            let number = u32::try_from(level).unwrap_or(0);
            let touched = work.counts.get(level).copied().unwrap_or(u32::MAX);
            let number = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("box"),
                contents: &[number, slice.saturating_mul(deep), touched, 0]
                    .map(u32::to_le_bytes)
                    .concat(),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let number = (5, number.as_entire_binding());
            let of_light = || {
                let [things, fields] = [&things, &fields].map(Clone::clone);
                [(0, cells.clone()), (1, things), (2, fields), (3, lit.clone()), number.clone()]
            };
            let of_probes = || {
                let written = wgpu::BindingResource::TextureView(probes);
                [(3, lit.clone()), (4, written), number.clone(), (6, met.clone())]
            };
            let of_rays = || {
                let touched = (7, work.touched.as_entire_binding());
                [(0, cells.clone()), (3, lit.clone()), number.clone(), (6, met.clone()), touched]
            };
            let pass = &mut pass;
            match job {
                Job::Fill => {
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
                Job::Send => {
                    self.send.run(device, pass, &work.dark, &of_rays(), [across, up, deep]);
                }
                Job::GatherOnce | Job::Gather => {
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
    let mut marks = levels.map(|level| Marks { things: level.mark(things), rays: 0, light: 0 });
    let mut rays = DefaultHasher::new();
    for mark in marks.iter_mut().rev() {
        mark.things.hash(&mut rays);
        mark.rays = rays.finish();
        mark.things.hash(&mut light);
        mark.light = light.finish();
    }
    marks
}

/// A number that says all of a thing.
fn mark_of(thing: &Thing) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&thing.bytes, thing.bounds.map(|it| it.to_array().map(f32::to_bits))).hash(&mut hasher);
    hasher.finish()
}

/// The places in the scene where cells changed since what was `sent` before, each with its box, the
/// largest first, and how many of them the rays of each box may meet. All rays go again when their
/// number is `u32::MAX`.
fn touched_since(
    sent: Option<&([Level; LEVELS], Vec<Bounds>)>,
    levels: &[Level; LEVELS],
    now: &[Bounds],
) -> (Vec<[Vec4; 2]>, [u32; LEVELS]) {
    let mut counts = [u32::MAX; LEVELS];
    let mut places = Vec::new();
    let Some((before, things)) = sent else { return (places, counts) };
    let changed = only_in_one(things, now);
    let boxes = levels.iter().zip(before).zip(&mut counts).enumerate();
    for (number, ((level, before), count)) in boxes.rev() {
        let mut of_level: Vec<[Vec4; 2]> = Vec::new();
        for bounds in &changed {
            let Some(place) = level.place_of_blocks(*bounds) else { continue };
            let place = place.map(|it| it.extend(number as f32));
            if !of_level.contains(&place) {
                of_level.push(place);
            }
        }
        places.append(&mut of_level);
        if level != before || places.len() > MOST_TOUCHED {
            break;
        }
        *count = u32::try_from(places.len()).unwrap_or(u32::MAX);
    }
    (places, counts)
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

    /// Where the cells of those blocks are in the scene.
    fn place_of_blocks(&self, bounds: [Vec3; 2]) -> Option<[Vec3; 2]> {
        let at = |block: u32| {
            let [x, y, z] = [block & 7, block >> 3 & 3, block >> 5];
            Vec3::from([x, y, z].map(|it| it as f32)) * BLOCK * self.cell + self.corner
        };
        let (first, last) = self
            .blocks_of(bounds)
            .fold(None, |range, block| Some((range.map_or(block, |(first, _)| first), block)))?;
        Some([at(first), at(last) + BLOCK * self.cell])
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

    #[test]
    fn rays_go_again_only_through_the_places_of_what_changed() {
        let boxes = |x: f32| {
            let projection = Projection::Perspective { fov_degrees: 60.0 };
            let camera = Camera { position: [x, 0.0, 0.0], target: [x, 0.0, 1.0], projection };
            levels_around(&Frame::new(camera, [0.0; 3]))
        };
        let thing = |x: f32| (x.to_bits().into(), [Vec3::splat(x), Vec3::splat(x + 0.6)]);
        let levels = boxes(0.0);
        let sent = (levels, vec![thing(1.0), thing(5.0)]);
        let all = u32::MAX;
        assert_eq!(touched_since(None, &levels, &sent.1), (Vec::new(), [all; LEVELS]));
        assert_eq!(touched_since(Some(&sent), &levels, &sent.1), (Vec::new(), [0; LEVELS]));
        // The two largest boxes do not see something so small, and the smallest one is not so high.
        let (places, counts) = touched_since(Some(&sent), &levels, &[thing(1.0)]);
        assert_eq!(counts, [2, 2, 1, 0, 0]);
        for [low, high] in places {
            let margin = BAND * levels[low.w as usize].cell;
            assert!(low.truncate().max_element() <= 5.0 - margin, "{low}");
            assert!(high.truncate().min_element() >= 5.6 + margin, "{high}");
        }
        // The smallest box moved with the camera, so its probes are in other places.
        let (_, counts) = touched_since(Some(&sent), &boxes(0.6), &sent.1);
        assert_eq!(counts, [all, 0, 0, 0, 0]);
        let many = (0..64_u8).map(|it| {
            let low = Vec3::new(f32::from(it % 8), 0.0, f32::from(it / 8)) * 2.0 - Vec3::splat(7.5);
            (u64::from(it), [low, low + 6.0])
        });
        let many: Vec<_> = many.collect();
        assert_eq!(touched_since(Some(&sent), &levels, &many).1[0], all);
    }
}
