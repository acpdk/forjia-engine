//! Lets the graphics card choose which clusters of the models it draws, without those that something
//! hides. It is the choice in two steps of Nanite.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;

use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::clusters::Clusters;
use crate::coat_images::CoatImages;
use crate::detail::UNSEEN;
use crate::frame::to_bytes;
use crate::pyramid::{Builder, Pyramid};
use crate::sight::Sight;
use crate::view::{LatePipeline, Stage, Views};

/// Pairs of a cluster and a place that one dispatch looks at: 65,535 groups of 64.
const BATCH_PAIRS: u32 = 65_535 * GROUP;
/// Pairs that the shader looks at together.
const GROUP: u32 = 64;
/// Most pairs of a picture: with 4 bytes each, half of what the default limits let a shader read.
const MOST_PAIRS: u32 = 16_000_000;
/// Bytes from one `Batch` to the next, as the default limits ask.
const BATCH_STEP: usize = 256;
/// Numbers of a `Batch`.
const BATCH_NUMBERS: usize = 7;
const BATCH_BYTES: usize = size_of::<[u32; BATCH_NUMBERS]>();
/// Numbers of a draw.
const DRAW_NUMBERS: u32 = 4;
const NUMBER: u32 = size_of::<u32>() as u32;

/// Where a material of the game finds its numbers in the group of bindings of a draw.
pub(crate) const BINDING_OF_COATS: u32 = 4;

/// How they are drawn, by whether they are double sided.
pub(crate) type Pipelines = BTreeMap<(Stage, bool), LatePipeline>;

/// The clusters of a mesh in the graphics card.
pub(crate) struct Cut {
    clusters: wgpu::Buffer,
    count: u32,
    most_corners: u32,
    /// As in [`Clusters`].
    replaced: Vec<f32>,
    /// Made when it is first drawn like this.
    group: OnceCell<wgpu::BindGroup>,
}

impl Cut {
    pub(crate) fn new(clusters: &Clusters, clusters_buffer: wgpu::Buffer) -> Self {
        let (count, most_corners) = (clusters.count(), clusters.most_corners);
        let replaced = clusters.replaced.clone();
        Self { clusters: clusters_buffer, count, most_corners, replaced, group: OnceCell::new() }
    }

    /// How many clusters, from the first, may be drawn where a mistake of `most` metres is not seen.
    pub(crate) fn count_with(&self, most: f32) -> u32 {
        u32::try_from(self.replaced.partition_point(|it| *it > most)).unwrap_or(u32::MAX)
    }

    pub(crate) fn count(&self) -> u32 {
        self.count
    }
}

/// A mesh to choose from, and where it is.
pub(crate) struct Mesh<'a> {
    pub(crate) cut: &'a Cut,
    pub(crate) vertices: &'a wgpu::Buffer,
    pub(crate) indices: &'a wgpu::Buffer,
    pub(crate) material: &'a wgpu::BindGroup,
    pub(crate) is_double_sided: bool,
    /// How many of its clusters to look at.
    pub(crate) count: u32,
    /// Its places in the buffer.
    pub(crate) places: Range<u32>,
}

/// The material of the game that some meshes have.
pub(crate) struct Coated<'a> {
    pub(crate) pipelines: &'a Pipelines,
    /// The numbers of each of their places.
    pub(crate) numbers: wgpu::Buffer,
    pub(crate) images: &'a CoatImages,
    /// Metres that it may take a corner from its place.
    pub(crate) reach: f32,
}

/// The meshes of a model, and their material when it is one of the game.
pub(crate) struct Group<'a, M> {
    pub(crate) meshes: M,
    pub(crate) coated: Option<Coated<'a>>,
}

/// A mesh in as many places as one dispatch looks at.
struct Batch<'a> {
    mesh: Mesh<'a>,
    /// Its place in the materials of the picture.
    look: usize,
    first_pair: u32,
    pairs: u32,
}

/// How the meshes of a group are drawn.
struct Drawing<'a> {
    /// Those of a material of the game.
    pipelines: Option<&'a Pipelines>,
    group: wgpu::BindGroup,
}

/// What to choose from in a picture.
pub(crate) struct Choices<'a> {
    batches: Vec<Batch<'a>>,
    /// How wrong they may be, in pixels.
    mistake: f32,
    places: wgpu::Buffer,
    /// A `Batch` of the shader for each draw, two for each batch.
    numbers: wgpu::Buffer,
    states: wgpu::Buffer,
    chosen: wgpu::Buffer,
    /// How much each draw draws, and the same before anything is chosen.
    draws: wgpu::Buffer,
    no_draws: wgpu::Buffer,
    drawings: Vec<Drawing<'a>>,
}

/// The batches of a picture with something in sight.
pub(crate) struct Seen<'a> {
    choices: &'a Choices<'a>,
    batches: Vec<usize>,
}

/// The picture whose depth is kept to choose in the next one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Target {
    Contact,
    Picture,
}

/// From where a picture is seen.
#[derive(Clone, Copy)]
pub(crate) struct Eye<'a> {
    pub(crate) target: Target,
    pub(crate) sight: &'a Sight,
    pub(crate) matrix: Mat4,
    pub(crate) size: (u32, u32),
}

/// Chooses clusters and draws them.
pub(crate) struct Cull {
    of_choice: wgpu::BindGroupLayout,
    of_draw: wgpu::BindGroupLayout,
    of_mesh: wgpu::BindGroupLayout,
    /// `of_draw` with what a material of the game reads.
    of_coated: wgpu::BindGroupLayout,
    for_coated: wgpu::PipelineLayout,
    first: wgpu::ComputePipeline,
    second: wgpu::ComputePipeline,
    pipelines: Pipelines,
    builder: Builder,
    pyramids: RefCell<BTreeMap<Target, Pyramid>>,
    /// How much was drawn last.
    #[cfg(test)]
    pub(crate) last_draws: RefCell<Option<wgpu::Buffer>>,
}

impl Cull {
    pub(crate) fn new(
        device: &wgpu::Device,
        views: &Views,
        materials: &wgpu::BindGroupLayout,
    ) -> Self {
        let (compute, vertex) = (wgpu::ShaderStages::COMPUTE, wgpu::ShaderStages::VERTEX);
        let (read, write) = (storage(true), storage(false));
        let depths = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let of_choice = layout_of(
            device,
            compute,
            &[uniform(true), uniform(false), read, write, write, write, depths],
        );
        let entries = entries_of(vertex, &[uniform(true), read, read, read]);
        let numbers = wgpu::BindGroupLayoutEntry {
            binding: BINDING_OF_COATS,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: read,
            count: None,
        };
        let images = CoatImages::layout(BINDING_OF_COATS + 1);
        let with_coat: Vec<_> = entries.iter().copied().chain([numbers]).chain(images).collect();
        let [of_draw, of_coated] = [&entries, &with_coat].map(|it| create_layout(device, it));
        let of_mesh = layout_of(device, compute | vertex, &[read; 3]);
        let layout = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("clusters"),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("choose clusters"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("cluster.wgsl"), include_str!("cull.wgsl")).into(),
            ),
        });
        let for_choice = layout(&[Some(&of_choice), Some(&of_mesh)]);
        let choose = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("choose clusters"),
                layout: Some(&for_choice),
                module: &shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let source = concat!(
            include_str!("moved.wgsl"),
            include_str!("place.wgsl"),
            include_str!("sheen.wgsl"),
            include_str!("surface.wgsl"),
            include_str!("model.wgsl"),
            include_str!("plain.wgsl"),
            include_str!("cluster.wgsl"),
            include_str!("chosen.wgsl")
        );
        let shader = Stage::compile(device, "clusters", source);
        let [for_draw, for_coated] = [&of_draw, &of_coated].map(|of_draw| {
            layout(&[Some(&views.layout), Some(materials), Some(of_draw), Some(&of_mesh)])
        });
        Self {
            first: choose("first"),
            second: choose("second"),
            of_choice,
            of_draw,
            of_mesh,
            of_coated,
            pipelines: pipelines_of(device, &for_draw, &shader),
            for_coated,
            builder: Builder::new(device),
            pyramids: RefCell::default(),
            #[cfg(test)]
            last_draws: RefCell::default(),
        }
    }

    /// What is drawn with the clusters that the graphics card chose: all that the camera sees. The
    /// shadows and the rooms, which are kept while nothing moves, are not.
    pub(crate) const STAGES: [Stage; 10] = [
        Stage::Picture,
        Stage::Around,
        Stage::Flat,
        Stage::First,
        Stage::CleanPicture,
        Stage::CleanAround,
        Stage::CleanFlat,
        Stage::Depth,
        Stage::Moved,
        Stage::Shiny,
    ];

    /// Those of a material of the game with that `shader`.
    pub(crate) fn pipelines_of_coat(&self, device: &wgpu::Device, shader: &str) -> Pipelines {
        let shader = Stage::compile_whole(device, "clusters", shader.to_string());
        pipelines_of(device, &self.for_coated, &shader)
    }

    /// Gets ready to choose from `groups`, that may be `mistake` pixels wrong, or nothing when there
    /// are none or too many. `moves` has how each place moved, if any did.
    pub(crate) fn prepare<'a, M: Iterator<Item = Mesh<'a>>>(
        &self,
        device: &wgpu::Device,
        (groups, mistake): (impl Iterator<Item = Group<'a, M>>, f32),
        (places, moves): (&wgpu::Buffer, Option<&wgpu::Buffer>),
    ) -> Option<Choices<'a>> {
        let (meshes, coats): (Vec<_>, Vec<_>) =
            groups.map(|group| (group.meshes, group.coated)).unzip();
        let batches = in_batches(meshes)?;
        let last = batches.last()?;
        let pairs = last.first_pair.saturating_add(last.pairs);
        let (mut numbers, mut no_draws) = (Vec::new(), Vec::new());
        for (index, batch) in (0_u32..).zip(&batches) {
            let draws = index.saturating_mul(2 * DRAW_NUMBERS);
            let Mesh { places, cut, .. } = &batch.mesh;
            let reach = coats.get(batch.look).and_then(Option::as_ref).map_or(0.0, |it| it.reach);
            for is_second in [0, 1] {
                let (first, pairs) = (batch.first_pair, batch.pairs);
                let of_batch: [u32; BATCH_NUMBERS] = [
                    places.start,
                    batch.mesh.count,
                    first,
                    pairs,
                    draws,
                    is_second,
                    reach.to_bits(),
                ];
                numbers.extend(of_batch.iter().flat_map(|it| it.to_le_bytes()));
                numbers.resize(numbers.len().next_multiple_of(BATCH_STEP), 0);
                no_draws.extend([cut.most_corners, 0, 0, 0].iter().flat_map(|it| it.to_le_bytes()));
            }
        }
        let filled = |contents: &[u8], usage| {
            let label = Some("clusters");
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        let empty = |size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("clusters"),
                size,
                usage: usage | wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            })
        };
        let of_pairs = u64::from(pairs).saturating_mul(NUMBER.into());
        let numbers = filled(&numbers, wgpu::BufferUsages::UNIFORM);
        let chosen = empty(of_pairs, wgpu::BufferUsages::empty());
        let usage = wgpu::BufferUsages::INDIRECT
            | wgpu::BufferUsages::COPY_DST
            // The tests read them.
            | wgpu::BufferUsages::COPY_SRC;
        let resources = [
            one_batch(&numbers),
            chosen.as_entire_binding(),
            places.as_entire_binding(),
            // Nobody reads them when nothing moved.
            moves.unwrap_or(places).as_entire_binding(),
        ];
        let plain = bind(device, &self.of_draw, resources.clone());
        let drawing = |coated: Option<Coated<'a>>| {
            let Some(Coated { pipelines, numbers, images, .. }) = coated else {
                return Drawing { pipelines: None, group: plain.clone() };
            };
            let resources = resources.iter().cloned().chain([numbers.as_entire_binding()]);
            let resources = resources.chain(images.resources());
            let group = bind(device, &self.of_coated, resources);
            Drawing { pipelines: Some(pipelines), group }
        };
        Some(Choices {
            drawings: coats.into_iter().map(drawing).collect(),
            places: places.clone(),
            states: empty(of_pairs, wgpu::BufferUsages::empty()),
            draws: empty(no_draws.len() as u64, usage),
            no_draws: filled(&no_draws, wgpu::BufferUsages::COPY_SRC),
            numbers,
            chosen,
            mistake,
            batches,
        })
    }

    /// Chooses what to draw first: what the last depth does not hide. It may miss something that is
    /// seen, until [`Self::choose_rest`].
    pub(crate) fn choose(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        seen: &Seen<'_>,
        eye: Eye<'_>,
    ) {
        let pyramids = self.pyramids.borrow();
        // The contact shade has already measured the depth of this same picture.
        let same = pyramids.get(&Target::Contact).filter(|it| it.matrix == Some(eye.matrix));
        let last = same.or(pyramids.get(&eye.target));
        let Choices { no_draws, draws, .. } = seen.choices;
        encoder.copy_buffer_to_buffer(no_draws, 0, draws, 0, None);
        #[cfg(test)]
        self.last_draws.replace(Some(draws.clone()));
        self.dispatch(device, encoder, (seen, eye.sight, eye.matrix), last, &self.first);
    }

    /// Chooses what is still missing, once `depth` has everything else that hides something.
    pub(crate) fn choose_rest(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        seen: &Seen<'_>,
        eye: Eye<'_>,
        depth: &wgpu::TextureView,
    ) {
        let mut pyramids = self.pyramids.borrow_mut();
        let new = || Pyramid::new(device, eye.size);
        let pyramid = pyramids.entry(eye.target).or_insert_with(new);
        if pyramid.size != eye.size {
            *pyramid = new();
        }
        pyramid.matrix = Some(eye.matrix);
        self.builder.fill(device, encoder, pyramid, depth);
        self.dispatch(device, encoder, (seen, eye.sight, eye.matrix), Some(pyramid), &self.second);
    }

    fn dispatch(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (seen, sight, matrix): (&Seen<'_>, &Sight, Mat4),
        pyramid: Option<&Pyramid>,
        pipeline: &wgpu::ComputePipeline,
    ) {
        let filled = pyramid.and_then(|it| Some((it, it.matrix?)));
        let (width, height) = filled.map_or((1, 1), |(it, _)| it.size);
        let has_depths = f32::from(u8::from(filled.is_some()));
        let (away, pixels) = sight.scale();
        let mut numbers = matrix.to_cols_array().to_vec();
        numbers.extend(filled.map_or(Mat4::IDENTITY, |(_, matrix)| matrix).to_cols_array());
        numbers.extend(away.to_array());
        // The shader asks for a mistake of `UNSEEN`.
        let pixels = pixels * UNSEEN / seen.choices.mistake;
        numbers.extend([width as f32, height as f32, pixels, has_depths]);
        let sight = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("choose clusters"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let choices = seen.choices;
        let depths = filled.map_or(&self.builder.no_numbers, |(it, _)| &it.view);
        let group = bind(
            device,
            &self.of_choice,
            [
                one_batch(&choices.numbers),
                sight.as_entire_binding(),
                choices.places.as_entire_binding(),
                choices.states.as_entire_binding(),
                choices.chosen.as_entire_binding(),
                choices.draws.as_entire_binding(),
                wgpu::BindingResource::TextureView(depths),
            ],
        );
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(pipeline);
        for (index, batch) in seen.batches() {
            pass.set_bind_group(0, &group, &[offset_of(index, false)]);
            pass.set_bind_group(1, self.group_of(device, &batch.mesh), &[]);
            pass.dispatch_workgroups(batch.pairs.div_ceil(GROUP), 1, 1);
        }
    }

    /// Draws what was chosen first or, with `is_rest`, what was missing. The first group of bindings
    /// is already there.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        seen: &Seen<'_>,
        is_rest: bool,
    ) {
        for (index, batch) in seen.batches() {
            let mesh = &batch.mesh;
            let Some(drawing) = seen.choices.drawings.get(batch.look) else { continue };
            let pipelines = drawing.pipelines.unwrap_or(&self.pipelines);
            let Some(pipeline) = pipelines.get(&(stage, mesh.is_double_sided)) else {
                continue;
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(1, mesh.material, &[]);
            pass.set_bind_group(2, &drawing.group, &[offset_of(index, is_rest)]);
            pass.set_bind_group(3, self.group_of(device, mesh), &[]);
            let draw = index.saturating_mul(2).saturating_add(is_rest.into()) as u64;
            let bytes = u64::from(DRAW_NUMBERS.saturating_mul(NUMBER));
            pass.draw_indirect(&seen.choices.draws, draw.saturating_mul(bytes));
        }
    }

    fn group_of<'a>(&self, device: &wgpu::Device, mesh: &Mesh<'a>) -> &'a wgpu::BindGroup {
        let buffers = [&mesh.cut.clusters, mesh.indices, mesh.vertices];
        let resources = buffers.map(|it| it.as_entire_binding());
        mesh.cut.group.get_or_init(|| bind(device, &self.of_mesh, resources))
    }
}

impl<'a> Choices<'a> {
    /// Those that `are_seen` in some of their places.
    pub(crate) fn seen(&'a self, are_seen: impl Fn(Range<u32>) -> bool) -> Seen<'a> {
        let batches = self.batches.iter().enumerate();
        let batches = batches.filter(|(_, batch)| are_seen(batch.mesh.places.clone()));
        Seen { choices: self, batches: batches.map(|(index, _)| index).collect() }
    }
}

impl Seen<'_> {
    fn batches(&self) -> impl Iterator<Item = (usize, &Batch<'_>)> {
        self.batches.iter().filter_map(|it| Some((*it, self.choices.batches.get(*it)?)))
    }
}

/// Nothing when they have too many pairs.
fn in_batches<'a>(
    groups: impl IntoIterator<Item = impl Iterator<Item = Mesh<'a>>>,
) -> Option<Vec<Batch<'a>>> {
    let groups = groups.into_iter().enumerate();
    let meshes = groups.flat_map(|(look, meshes)| meshes.map(move |mesh| (look, mesh)));
    let mut batches = Vec::new();
    let mut first_pair = 0_u32;
    for (look, mesh) in meshes.filter(|(_, mesh)| mesh.count > 0) {
        let count = mesh.count;
        let most_places = BATCH_PAIRS.checked_div(count).filter(|it| *it > 0)?;
        let mut start = mesh.places.start;
        while start < mesh.places.end {
            let end = start.saturating_add(most_places).min(mesh.places.end);
            let pairs = end.saturating_sub(start).saturating_mul(count);
            let mesh = Mesh { places: start..end, ..mesh };
            batches.push(Batch { mesh, look, first_pair, pairs });
            first_pair = first_pair.saturating_add(pairs);
            start = end;
        }
        if first_pair > MOST_PAIRS {
            return None;
        }
    }
    Some(batches)
}

/// Where the numbers of a draw of a batch are.
fn offset_of(index: usize, is_second: bool) -> u32 {
    let draw = index.saturating_mul(2).saturating_add(is_second.into());
    u32::try_from(draw.saturating_mul(BATCH_STEP)).unwrap_or(u32::MAX)
}

fn one_batch(buffer: &wgpu::Buffer) -> wgpu::BindingResource<'_> {
    let size = wgpu::BufferSize::new(BATCH_BYTES as u64);
    wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset: 0, size })
}

fn storage(read_only: bool) -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Storage { read_only },
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn uniform(has_dynamic_offset: bool) -> wgpu::BindingType {
    let ty = wgpu::BufferBindingType::Uniform;
    wgpu::BindingType::Buffer { ty, has_dynamic_offset, min_binding_size: None }
}

fn layout_of(
    device: &wgpu::Device,
    visibility: wgpu::ShaderStages,
    kinds: &[wgpu::BindingType],
) -> wgpu::BindGroupLayout {
    create_layout(device, &entries_of(visibility, kinds))
}

fn entries_of(
    visibility: wgpu::ShaderStages,
    kinds: &[wgpu::BindingType],
) -> Vec<wgpu::BindGroupLayoutEntry> {
    let entry = |(binding, ty): (u32, &wgpu::BindingType)| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: *ty,
        count: None,
    };
    (0..).zip(kinds).map(entry).collect()
}

fn create_layout(
    device: &wgpu::Device,
    entries: &[wgpu::BindGroupLayoutEntry],
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("clusters"),
        entries,
    })
}

fn bind<'a>(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: impl IntoIterator<Item = wgpu::BindingResource<'a>>,
) -> wgpu::BindGroup {
    let entry = |(binding, resource)| wgpu::BindGroupEntry { binding, resource };
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("clusters"),
        layout,
        entries: &(0..).zip(resources).map(entry).collect::<Vec<_>>(),
    })
}

/// All wait until they are used.
fn pipelines_of(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> Pipelines {
    let looks = Cull::STAGES.into_iter().flat_map(|stage| [(stage, false), (stage, true)]);
    let pipelines = looks.map(|look| {
        let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
        let create = move || create_pipeline(&device, &layout, &shader, look);
        (look, LatePipeline::new(Box::new(create)))
    });
    pipelines.collect()
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    (stage, is_double_sided): (Stage, bool),
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("clusters"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if stage == Stage::Moved { "chosen_moved" } else { "chosen_vertex" }),
            compilation_options: stage.options(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: (!is_double_sided).then_some(wgpu::Face::Back),
            ..Default::default()
        },
        depth_stencil: stage.depth(true),
        multisample: stage.multisample(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: stage.options(),
            targets: &stage.targets(None),
        }),
        multiview_mask: None,
        cache: None,
    })
}
