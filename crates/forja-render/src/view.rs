#[cfg(target_arch = "wasm32")]
use std::cell::LazyCell;
use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash};

use forja_schema::{Camera, FAR_METRES, Look, Projection};
use glam::{Mat4, Vec3, Vec4};
use wgpu::util::DeviceExt;

use crate::contact::SHADE;
use crate::device::Device;
use crate::finish::create_step;
use crate::flat_shadows::{self, FlatMaps};
use crate::frame::{eye_of, to_bytes, view_projection};
use crate::kept::Map;
use crate::lamp_shadows::{self, LampShadow};
use crate::lamps::LampTiles;
use crate::many::{Grid, ManyLamps};
use crate::painter::{DEPTH, LIGHT, MOVES};
use crate::reflections::SHARE;
use crate::shadows::{MAPS, SIDE, ShadowMap};
use crate::slots::KeptLamps;
use crate::steady::moved;
use crate::summed::ALL_LEVELS;
use crate::volume::create_cells;
use crate::world::Around;
use crate::{Art, Frame, Item, PlacedLamp, reflections};

/// Samples of each pixel in a clean picture: every graphics card can do this many.
pub(crate) const SAMPLES: u32 = 4;

/// What is drawn: the picture, what the middle of a room sees, only how far each thing is, or what
/// the sun sees.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Stage {
    Picture,
    /// The picture with the light that bounces around the camera.
    Around,
    /// The picture with the shadows that few scenes ask for: lamps with `flat_shadows`, or a `focus`.
    Flat,
    /// What stops the light of a flat level, for the light that bounces off it.
    Blockers,
    /// What receives the light of a flat level and does not stop it.
    Backs,
    Room,
    /// How far each sample of a picture of several samples is, before anything is lit.
    First,
    /// [`Self::Picture`], [`Self::Around`] and [`Self::Flat`] with several samples of each pixel. They only
    /// light the samples that [`Self::First`] found.
    CleanPicture,
    CleanAround,
    CleanFlat,
    Depth,
    Shadows,
    /// Where what moved was in the last picture.
    Moved,
    /// What shines, for what it reflects of the picture.
    Shiny,
}

/// A pipeline made when it is first used, because a game without rooms should not wait for theirs.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type LatePipeline =
    std::sync::LazyLock<wgpu::RenderPipeline, Box<dyn FnOnce() -> wgpu::RenderPipeline + Send>>;
/// Nothing of a browser may go to another thread.
#[cfg(target_arch = "wasm32")]
pub(crate) type LatePipeline =
    LazyCell<wgpu::RenderPipeline, Box<dyn FnOnce() -> wgpu::RenderPipeline>>;

/// Makes them now with every core, and not when they are first used.
#[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "a browser says it to all"))]
pub(crate) fn get_ready<'a>(
    device: &wgpu::Device,
    pipelines: impl IntoIterator<Item = &'a LatePipeline>,
) {
    let all: Vec<_> = pipelines.into_iter().collect();
    #[cfg(not(target_arch = "wasm32"))]
    crate::mistakes::bring(forja_assets::in_parallel(&all, |it| {
        // Each thread has its own mistakes.
        let watch = crate::mistakes::Watch::start(device, wgpu::ErrorFilter::Validation);
        LatePipeline::force(it);
        watch.end()
    }));
    #[cfg(target_arch = "wasm32")]
    for it in all {
        LatePipeline::force(it);
    }
}

/// The first group of bindings of every shader that draws things: the camera, the sun and the
/// shadows.
pub(crate) struct Views {
    pub(crate) layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Takes the place of the maps when there are none, and while they are drawn.
    no_shadows: wgpu::TextureView,
    /// Takes the place of the contact shade.
    no_contact: wgpu::TextureView,
    no_reflections: wgpu::TextureView,
    no_volume: wgpu::TextureView,
    no_world: Around,
    no_flat: wgpu::TextureView,
    /// Takes the place of the lamps and their cells when they are not many.
    not_many: [wgpu::Buffer; 2],
    smoothing: wgpu::Sampler,
    /// Made when a scene first has shadows.
    shadows: OnceCell<wgpu::TextureView>,
    lamp_shadows: OnceCell<wgpu::TextureView>,
    /// Made when a scene first has a lit fog.
    volume: OnceCell<wgpu::TextureView>,
}

/// From where and how a picture is seen.
#[derive(Clone, Copy)]
pub(crate) struct Eye<'a> {
    /// The camera of the frame, maybe moved.
    pub(crate) camera: &'a Camera,
    pub(crate) size: (u32, u32),
    /// Whether images are moved to a whole pixel.
    pub(crate) has_grid: bool,
    /// The share of the width of the final picture that `size` has.
    pub(crate) resolution: f32,
    /// How many pixels everything is moved, to the right and down.
    pub(crate) shift: [f32; 2],
    /// From the scene to the last picture, without its shift.
    pub(crate) last: Mat4,
    /// The ball around what matters, whose shadows are as soft as real ones.
    pub(crate) matters: Option<(Vec3, f32)>,
    /// Whether `mirrors.wgsl` adds later what shiny surfaces reflect.
    pub(crate) has_mirrors: bool,
    /// Whether it follows the last picture, and is joined to it.
    pub(crate) follows: bool,
    /// The lamps when they are many.
    pub(crate) many: Option<&'a KeptLamps>,
    pub(crate) flat: &'a FlatMaps,
}

/// The views of one picture.
pub(crate) struct Prepared {
    pub(crate) picture: wgpu::BindGroup,
    /// From the scene to the picture.
    pub(crate) matrix: Mat4,
    /// The same without the light in the fog, to compute it. Only when it is lit.
    pub(crate) volume: Option<wgpu::BindGroup>,
    /// The camera without contact shade, to measure it.
    pub(crate) depth: wgpu::BindGroup,
    pub(crate) shadows: ShadowViews,
}

/// What the sun and the lamps see.
pub(crate) struct ShadowViews {
    /// One for each map of the sun.
    pub(crate) sun: Vec<wgpu::BindGroup>,
    /// The lamps with shadows, with a view for each map.
    pub(crate) lamps: Vec<(LampShadow, Vec<wgpu::BindGroup>)>,
    /// Pixels of a side of those maps.
    pub(crate) lamp_side: u32,
}

/// What the middle of a room sees to all sides, before the graphics card knows it.
pub(crate) struct RoomView {
    pub(crate) faces: [Mat4; reflections::FACES as usize],
    /// The shader's `View` for each side.
    numbers: [Vec<u8>; reflections::FACES as usize],
    lamps: LampTiles,
    pub(crate) sun_map: Option<ShadowMap>,
    flat: FlatMaps,
}

impl RoomView {
    /// `kept` has the lamps when they are many.
    pub(crate) fn new(
        room: &Item,
        frame: &Frame,
        sun_map: Option<ShadowMap>,
        (kept, flat): (Option<&KeptLamps>, &FlatMaps),
    ) -> Self {
        let camera = Camera {
            position: room.position,
            target: (Vec3::from(room.position) + Vec3::X).into(),
            projection: Projection::Perspective { fov_degrees: 90.0 },
        };
        let faces = reflections::faces_of(room);
        let numbers = faces.map(|it| {
            let of_sun = sun_map.as_slice();
            view_bytes(it, &camera, ([false; 3], -1.0, 1.0), STILL, (frame, of_sun))
        });
        let size = (reflections::SIDE, reflections::SIDE);
        let lamps = tiles_of(frame, (kept, flat), None, room.position.into(), size);
        Self { faces, numbers, lamps, sun_map, flat: flat.clone() }
    }

    /// From the scene to every picture that it needs, those of the shadows too, but not those that
    /// are drawn before.
    pub(crate) fn matrices(&self) -> impl Iterator<Item = Mat4> {
        let of_sun = self.sun_map.iter().map(|map| map.matrix);
        let drawn_here = self.lamps.shadows.iter().filter(|_| !self.lamps.are_kept);
        let of_lamps = drawn_here.flat_map(|it| &it.maps).map(|map| map.matrix);
        self.faces.into_iter().chain(of_sun).chain(of_lamps)
    }

    /// The corners of the maps of lamps that are drawn before.
    pub(crate) fn kept_corners(&self) -> impl Iterator<Item = (u32, u32)> {
        let kept = self.lamps.shadows.iter().filter(|_| self.lamps.are_kept);
        kept.flat_map(|it| &it.maps).map(|map| map.corner)
    }

    /// Adds to `hasher` the light and where it looks from.
    pub(crate) fn mark(&self, hasher: &mut DefaultHasher) {
        (&self.numbers, &self.lamps.lamps, self.flat.mark).hash(hasher);
    }
}

/// The rooms of a picture, with what they reflect and the light that bounces in them.
pub(crate) type Rooms<'a> = (&'a [Item], &'a [wgpu::TextureView; 2]);

/// What lights a picture besides the sun and the lamps: the contact shade, the rooms, and what is
/// around the camera.
pub(crate) type Lit<'a> = (Option<&'a wgpu::TextureView>, Option<Rooms<'a>>, Option<&'a Around>);

/// The light of a scene for what is around the camera, before the graphics card knows it.
pub(crate) struct WorldView {
    numbers: Vec<u8>,
    lamps: LampTiles,
}

impl WorldView {
    /// `middle` moves little, so that the numbers do not change with every step of the camera.
    pub(crate) fn new(frame: &Frame, middle: Vec3) -> Self {
        let camera = Camera {
            position: middle.into(),
            target: (middle + Vec3::X).into(),
            projection: Projection::Perspective { fov_degrees: 90.0 },
        };
        let extras = ([false; 3], 0.0, 1.0);
        let numbers = view_bytes(Mat4::IDENTITY, &camera, extras, STILL, (frame, &[]));
        // The light looks for what hides each lamp in its own cells, so it needs none of their maps.
        let shadow = |it: &PlacedLamp| it.lamp.shadows.then(|| LampShadow::new(it, 0, 1));
        let shadows: Vec<_> = frame.lamps.iter().map(shadow).collect();
        let lamps = LampTiles::new(&frame.lamps, Some(&shadows), &[], None, middle, (1, 1));
        Self { numbers, lamps }
    }

    /// Adds the light to `hasher`.
    pub(crate) fn mark(&self, hasher: &mut DefaultHasher) {
        (&self.numbers, &self.lamps.lamps).hash(hasher);
    }
}

/// The textures that a view reads.
struct Textures<'a> {
    shadows: &'a wgpu::TextureView,
    contact: &'a wgpu::TextureView,
    lamp_shadows: &'a wgpu::TextureView,
    reflections: &'a wgpu::TextureView,
    bounces: &'a wgpu::TextureView,
    volume: &'a wgpu::TextureView,
    world: &'a Around,
    flat: &'a wgpu::TextureView,
}

impl Stage {
    /// How a surface takes light, and what it reflects of the picture.
    pub(crate) const SHARE: &str = include_str!("share.wgsl");
    pub(crate) const ALONE: &str = include_str!("alone.wgsl");

    pub(crate) const ALL: [Self; 12] = [
        Self::Picture,
        Self::Around,
        Self::Flat,
        Self::Room,
        Self::First,
        Self::CleanPicture,
        Self::CleanAround,
        Self::CleanFlat,
        Self::Depth,
        Self::Shadows,
        Self::Moved,
        Self::Shiny,
    ];

    /// Those of images, which find how far they are while they are lit.
    pub(crate) const OF_IMAGES: [Self; 12] = [
        Self::Picture,
        Self::Around,
        Self::Flat,
        Self::Blockers,
        Self::Backs,
        Self::Room,
        Self::CleanPicture,
        Self::CleanAround,
        Self::CleanFlat,
        Self::Depth,
        Self::Shadows,
        Self::Moved,
    ];

    /// Joins a shader with what all of them share.
    pub(crate) fn source(source: &str) -> String {
        Self::source_with(Self::SHARE, Self::ALONE, source)
    }

    /// The same with others in place of [`Self::SHARE`] and [`Self::ALONE`].
    pub(crate) fn source_with(share: &str, alone: &str, source: &str) -> String {
        let shared = [
            include_str!("light.wgsl"),
            include_str!("around.wgsl"),
            include_str!("prepared.wgsl"),
        ];
        [&shared.concat(), include_str!("many.wgsl"), share, alone, source].concat()
    }

    /// Prepares a shader with what all of them share.
    pub(crate) fn compile(device: &Device, label: &str, source: &str) -> wgpu::ShaderModule {
        Self::compile_whole(device, label, Self::source(source))
    }

    /// Prepares a shader that already has it.
    pub(crate) fn compile_whole(
        device: &Device,
        label: &str,
        source: String,
    ) -> wgpu::ShaderModule {
        device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl((source + &device.known.source()).into()),
        })
    }

    /// The function of the shader for each pixel. Those that need none to draw their shadow have no
    /// function with that name.
    pub(crate) fn entry_point(self) -> &'static str {
        match self {
            Self::Room => "fragment_in_room",
            Self::First => "first_depth",
            Self::Depth | Self::Shadows => "shadow",
            Self::Moved => "moved",
            Self::Shiny => "shiny",
            _ => "fragment",
        }
    }

    /// The same for what may have no holes.
    pub(crate) fn entry_point_of(self, has_holes: bool) -> &'static str {
        if self == Self::First && !has_holes { "first_depth_whole" } else { self.entry_point() }
    }

    /// The one with several samples of each pixel.
    pub(crate) fn clean(self) -> Self {
        match self {
            Self::Picture => Self::CleanPicture,
            Self::Around => Self::CleanAround,
            Self::Flat => Self::CleanFlat,
            _ => self,
        }
    }

    /// What draws the solid things of the pictures of a game with `art`, to make it before the game starts.
    pub(crate) fn of_game(art: &Art) -> Vec<Self> {
        let of_look = |look: &Look| {
            let stage = if look.bounced_light { Self::Around } else { Self::Picture };
            let is_clean = look.smooth_edges && art.pixels.is_none();
            if is_clean { vec![Self::First, stage.clean()] } else { vec![stage] }
        };
        let stages: BTreeSet<Self> = art.looks.iter().flat_map(of_look).collect();
        if stages.is_empty() { vec![Self::Picture] } else { stages.into_iter().collect() }
    }

    /// The same for images, which a level seen without perspective draws with one sample of each pixel.
    pub(crate) fn of_images(art: &Art) -> impl Iterator<Item = Self> {
        [Self::Picture, Self::Depth, Self::Shadows].into_iter().chain(Self::of_game(art))
    }

    pub(crate) fn is_clean(self) -> bool {
        matches!(self, Self::CleanPicture | Self::CleanAround | Self::CleanFlat)
    }

    pub(crate) fn multisample(self) -> wgpu::MultisampleState {
        let count = if self.is_clean() || self == Self::First { SAMPLES } else { 1 };
        wgpu::MultisampleState { count, ..Default::default() }
    }

    /// The function of the shader for each corner of what may move.
    pub(crate) fn vertex_entry_point(self) -> &'static str {
        if self == Self::Moved { "vertex_moved" } else { "vertex" }
    }

    /// Leaves out of the shader the light that only [`Self::Around`] has, the shadows that only
    /// [`Self::Flat`] has, and the soft ones that both have.
    pub(crate) fn options(self) -> wgpu::PipelineCompilationOptions<'static> {
        let constants: &[_] = match self {
            Self::Around => &[("KNOWS_SOFT", 1.0)],
            Self::Flat => &[
                ("KNOWS_AROUND", 0.0),
                ("KNOWS_PREPARED", 0.0),
                ("KNOWS_FLAT", 1.0),
                ("KNOWS_SOFT", 1.0),
            ],
            Self::Blockers => &[
                ("KNOWS_AROUND", 0.0),
                ("KNOWS_PREPARED", 0.0),
                ("KNOWS_FLAT", 1.0),
                ("ONLY", 1.0),
            ],
            Self::Backs => &[
                ("KNOWS_AROUND", 0.0),
                ("KNOWS_PREPARED", 0.0),
                ("KNOWS_FLAT", 1.0),
                ("ONLY", 2.0),
            ],
            // What a mirror shows has it too.
            Self::Room => &[("KNOWS_AROUND", 0.0)],
            Self::CleanPicture => {
                &[("KNOWS_AROUND", 0.0), ("KNOWS_PREPARED", 0.0), ("IS_CLEAN", 1.0)]
            }
            Self::CleanAround => &[("KNOWS_SOFT", 1.0), ("IS_CLEAN", 1.0)],
            Self::CleanFlat => &[
                ("KNOWS_AROUND", 0.0),
                ("KNOWS_PREPARED", 0.0),
                ("KNOWS_FLAT", 1.0),
                ("KNOWS_SOFT", 1.0),
                ("IS_CLEAN", 1.0),
            ],
            Self::First | Self::Depth | Self::Shadows | Self::Moved => {
                &[("KNOWS_AROUND", 0.0), ("KNOWS_PREPARED", 0.0), ("SHOWS_NORMALS", 0.0)]
            }
            _ => &[("KNOWS_AROUND", 0.0), ("KNOWS_PREPARED", 0.0)],
        };
        wgpu::PipelineCompilationOptions { constants, ..Default::default() }
    }

    /// Whether the light of `frame` bounces across x and y, as in a flat level.
    pub(crate) fn bounces_flat(frame: &Frame) -> bool {
        frame.look.as_ref().is_some_and(|look| look.bounced_light)
            && (frame.sprites.iter().any(|it| it.blocks_light)
                || frame.maps.iter().any(|it| it.blocks_light))
    }

    /// The one that draws `frame`.
    pub(crate) fn of_picture(frame: &Frame) -> Self {
        let has_around = frame.look.as_ref().is_some_and(|look| look.bounced_light);
        let has_focus = frame.look.as_ref().is_some_and(|look| look.focus.is_some())
            || !frame.focused.is_empty();
        match has_focus || frame.lamps.iter().any(|it| it.lamp.flat_shadows) {
            _ if Self::bounces_flat(frame) => Self::Flat,
            _ if has_around => Self::Around,
            true => Self::Flat,
            false => Self::Picture,
        }
    }

    pub(crate) fn targets(
        self,
        blend: Option<wgpu::BlendState>,
    ) -> Vec<Option<wgpu::ColorTargetState>> {
        let write_mask = wgpu::ColorWrites::ALL;
        let target = |format| Some(wgpu::ColorTargetState { format, blend, write_mask });
        match self {
            // The pass that it is part of has the light too.
            Self::First => vec![Some(wgpu::ColorTargetState {
                write_mask: wgpu::ColorWrites::empty(),
                ..LIGHT.into()
            })],
            Self::Room => vec![target(LIGHT), target(SHARE)],
            Self::Depth | Self::Shadows => Vec::new(),
            Self::Moved => vec![Some(MOVES.into())],
            Self::Shiny => vec![Some(LIGHT.into()), Some(SHARE.into())],
            _ => vec![target(LIGHT)],
        }
    }

    /// Whether it needs the colour of things.
    pub(crate) fn is_lit(self) -> bool {
        matches!(self, Self::Picture | Self::Around | Self::Flat | Self::Room) || self.is_clean()
    }

    /// Whether it only draws what the picture already shows.
    fn is_after(self) -> bool {
        matches!(self, Self::Moved | Self::Shiny)
    }

    /// For what [`Self::First`] draws too.
    pub(crate) fn depth(self, writes: bool) -> Option<wgpu::DepthStencilState> {
        let own = self.own_depth(writes)?;
        if !(writes && self.is_clean()) {
            return Some(own);
        }
        Some(wgpu::DepthStencilState {
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Equal),
            ..own
        })
    }

    /// For what is the first to say how far it is.
    pub(crate) fn own_depth(self, writes: bool) -> Option<wgpu::DepthStencilState> {
        let bias = match self {
            // Pushes the shadow into the thing, more where the light grazes it.
            Self::Shadows => wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            _ => Default::default(),
        };
        Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(writes && !self.is_after()),
            // Only the pixels of the picture that show it.
            depth_compare: Some(if self.is_after() {
                wgpu::CompareFunction::Equal
            } else {
                wgpu::CompareFunction::Less
            }),
            stencil: Default::default(),
            bias,
        })
    }
}

impl Views {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        // Not for corners, because every shader has few buffers like these in each stage.
        let lamps_entry = |binding| wgpu::BindGroupLayoutEntry {
            visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ..entry(
                binding,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            )
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("view"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
                entry(
                    3,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    4,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    5,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    6,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    7,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    8,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(9, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(
                    10,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                ),
                entry(
                    11,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                ),
                entry(
                    12,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    13,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                lamps_entry(MANY_LAMPS),
                lamps_entry(MANY_LAMPS.saturating_add(1)),
                entry(
                    FLAT_SHADOWS,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadows"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        Self {
            layout,
            sampler,
            no_shadows: create_map(device, (1, 1)),
            no_contact: create_step(device, SHADE, (1, 1)),
            no_reflections: reflections::no_reflections(device),
            no_volume: create_cells(device, true),
            no_world: no_world(device),
            no_flat: flat_shadows::create(device, 1).create_view(&Default::default()),
            not_many: many_buffers(device, &ManyLamps::none()),
            smoothing: reflections::create_sampler(device),
            shadows: OnceCell::new(),
            lamp_shadows: OnceCell::new(),
            volume: OnceCell::new(),
        }
    }

    /// What takes the place of the light around the camera when there is none.
    pub(crate) fn no_world(&self) -> &Around {
        &self.no_world
    }

    /// Where the shadows are drawn, the maps two by two.
    pub(crate) fn shadows(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        let side = SIDE.saturating_mul(2);
        self.shadows.get_or_init(|| create_map(device, (side, side)))
    }

    /// Where the light in the fog is written.
    pub(crate) fn volume(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        self.volume.get_or_init(|| create_cells(device, false))
    }

    /// Where the shadows of the lamps are drawn.
    pub(crate) fn lamp_shadows(&self, device: &wgpu::Device) -> &wgpu::TextureView {
        self.lamp_shadows.get_or_init(|| create_map(device, lamp_shadows::SIZE))
    }

    /// `rooms` have their reflections in the texture.
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        Eye {
            camera,
            size,
            has_grid,
            resolution,
            shift,
            last,
            matters,
            many,
            flat,
            has_mirrors,
            ..
        }: Eye<'_>,
        frame: &Frame,
        maps: Option<&[ShadowMap; MAPS]>,
        (contact, rooms, world): Lit<'_>,
    ) -> Prepared {
        let still = view_projection(camera, size.0 as f32 / size.1 as f32);
        let matrix = moved(still, shift, size);
        let of_sun = maps.map_or(&[][..], |maps| &maps[..]);
        let (rooms, textures) = rooms.map_or((&[][..], None), |(rooms, it)| (rooms, Some(it)));
        let [reflections, bounces] = textures
            .map_or([&self.no_reflections; 2], |[reflections, bounces]| [reflections, bounces]);
        let has = [has_grid, contact.is_some(), has_mirrors];
        let extras = (has, rooms.len() as f32, resolution);
        let [right, down] = shift;
        let shift = [right / size.0 as f32, down / size.1 as f32];
        let matters = matters.map_or(Vec4::ZERO, |(middle, radius)| middle.extend(radius));
        let of_eye = (shift, last, size, matters);
        let numbers = view_bytes(matrix, camera, extras, of_eye, (frame, of_sun));
        let eye = Vec3::from(camera.position);
        let found = tiles_of(frame, (many, flat), Some(matrix), eye, size);
        let many = many.map(|kept| {
            let is_deep = matches!(camera.projection, Projection::Perspective { .. });
            ManyLamps::new(kept, &flat.rows, &Grid { matrix: still, eye, is_deep })
        });
        let lights = Lights {
            many: many.map(|it| many_buffers(device, &it)),
            ..Lights::new(device, queue, &found, rooms)
        };
        let mut textures = Textures {
            contact: contact.unwrap_or(&self.no_contact),
            reflections,
            bounces,
            world: world.unwrap_or(&self.no_world),
            ..self.shadows_of(device, maps.is_some(), &found, flat)
        };
        let volume = frame
            .fog
            .as_ref()
            .is_some_and(|fog| fog.lit)
            .then(|| self.bind(device, &numbers, &textures, &lights));
        if volume.is_some() {
            textures.volume = self.volume(device);
        }
        Prepared {
            matrix,
            volume,
            picture: self.bind(device, &numbers, &textures, &lights),
            depth: self.bind(device, &numbers, &self.nothing(), &lights),
            shadows: self.prepare_shadows(device, (camera, frame), of_sun, (found, &lights)),
        }
    }

    /// The view to each side of a room, without the light that `bounces` in it, one with it, and those
    /// of the shadows in it.
    pub(crate) fn prepare_room(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
        (room, bounces, world): (&Item, &wgpu::TextureView, Option<&Around>),
        RoomView { numbers, lamps, sun_map, flat, .. }: RoomView,
    ) -> (Vec<wgpu::BindGroup>, wgpu::BindGroup, ShadowViews) {
        let lights = Lights::new(device, queue, &lamps, &[*room]);
        let world = world.unwrap_or(&self.no_world);
        let of_sun = sun_map.is_some();
        let textures = Textures { world, ..self.shadows_of(device, of_sun, &lamps, &flat) };
        let faces = numbers.iter().map(|it| self.bind(device, it, &textures, &lights)).collect();
        let [any, ..] = &numbers;
        let relight =
            self.bind(device, any, &Textures { bounces, world, ..self.nothing() }, &lights);
        let maps = sun_map.as_slice();
        let from = (&frame.camera, frame);
        (faces, relight, self.prepare_shadows(device, from, maps, (lamps, &lights)))
    }

    /// The light of a scene, for each of `worlds`.
    pub(crate) fn bind_world(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        WorldView { numbers, lamps }: WorldView,
        worlds: [&Around; 2],
    ) -> [wgpu::BindGroup; 2] {
        let lights = Lights::new(device, queue, &lamps, &[]);
        worlds.map(|world| {
            self.bind(device, &numbers, &Textures { world, ..self.nothing() }, &lights)
        })
    }

    /// What `camera` sees of a flat level, with the light that bounced before.
    pub(crate) fn bind_flat(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
        (camera, size): (&Camera, (u32, u32)),
        (flat, world): (&FlatMaps, &Around),
    ) -> wgpu::BindGroup {
        let matrix = view_projection(camera, size.0 as f32 / size.1 as f32);
        let mut seen = Frame::new(camera.clone(), frame.background);
        seen.sun = frame.sun.clone();
        seen.sky.clone_from(&frame.sky);
        seen.lamps.clone_from(&frame.lamps);
        seen.lamps.iter_mut().for_each(|it| it.lamp.shadows = false);
        let numbers = view_bytes(matrix, camera, ([false; 3], 0.0, 1.0), STILL, (&seen, &[]));
        let lamps = tiles_of(&seen, (None, flat), Some(matrix), camera.position.into(), size);
        let lights = Lights::new(device, queue, &lamps, &[]);
        let flat = flat.view.as_ref().unwrap_or(&self.no_flat);
        self.bind(device, &numbers, &Textures { flat, world, ..self.nothing() }, &lights)
    }

    /// The view of each map of lamps that are drawn before the rest.
    pub(crate) fn prepare_kept(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &Frame,
        maps: &[Map],
    ) -> Vec<wgpu::BindGroup> {
        let lights = Lights::new(
            device,
            queue,
            &LampTiles::new(&[], None, &[], None, Vec3::ZERO, (1, 1)),
            &[],
        );
        let view =
            |map: &Map| self.shadow_view(device, map.matrix, (&frame.camera, frame), &lights);
        maps.iter().map(view).collect()
    }

    fn shadow_view(
        &self,
        device: &wgpu::Device,
        matrix: Mat4,
        (camera, frame): (&Camera, &Frame),
        lights: &Lights,
    ) -> wgpu::BindGroup {
        let numbers = view_bytes(matrix, camera, ([false; 3], 0.0, 1.0), STILL, (frame, &[]));
        self.bind(device, &numbers, &self.nothing(), lights)
    }

    fn prepare_shadows(
        &self,
        device: &wgpu::Device,
        from: (&Camera, &Frame),
        maps: &[ShadowMap],
        (found, lights): (LampTiles, &Lights),
    ) -> ShadowViews {
        let from = |matrix| self.shadow_view(device, matrix, from, lights);
        let views = |lamp: LampShadow| {
            let views = lamp.maps.iter().map(|map| from(map.matrix)).collect();
            (lamp, views)
        };
        let to_draw = if found.are_kept { Vec::new() } else { found.shadows };
        ShadowViews {
            sun: maps.iter().map(|map| from(map.matrix)).collect(),
            lamp_side: found.shadow_side,
            lamps: to_draw.into_iter().map(views).collect(),
        }
    }

    fn nothing(&self) -> Textures<'_> {
        Textures {
            shadows: &self.no_shadows,
            contact: &self.no_contact,
            lamp_shadows: &self.no_shadows,
            reflections: &self.no_reflections,
            bounces: &self.no_reflections,
            volume: &self.no_volume,
            world: &self.no_world,
            flat: &self.no_flat,
        }
    }

    fn shadows_of<'a>(
        &'a self,
        device: &wgpu::Device,
        has_sun: bool,
        lamps: &LampTiles,
        flat: &'a FlatMaps,
    ) -> Textures<'a> {
        let nothing = self.nothing();
        Textures {
            shadows: if has_sun { self.shadows(device) } else { nothing.shadows },
            lamp_shadows: if lamps.shadows.is_empty() {
                nothing.lamp_shadows
            } else {
                self.lamp_shadows(device)
            },
            flat: flat.view.as_ref().unwrap_or(nothing.flat),
            ..nothing
        }
    }

    fn bind(
        &self,
        device: &wgpu::Device,
        contents: &[u8],
        textures: &Textures<'_>,
        lights: &Lights,
    ) -> wgpu::BindGroup {
        let usage = wgpu::BufferUsages::UNIFORM;
        let label = Some("view");
        let numbers =
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage });
        let (levels, probes) = textures.world;
        let resources = [
            numbers.as_entire_binding(),
            wgpu::BindingResource::TextureView(textures.shadows),
            wgpu::BindingResource::Sampler(&self.sampler),
            lights.lamps.as_entire_binding(),
            wgpu::BindingResource::TextureView(&lights.tiles),
            wgpu::BindingResource::TextureView(textures.contact),
            wgpu::BindingResource::TextureView(textures.lamp_shadows),
            lights.rooms.as_entire_binding(),
            wgpu::BindingResource::TextureView(textures.reflections),
            wgpu::BindingResource::Sampler(&self.smoothing),
            wgpu::BindingResource::TextureView(textures.bounces),
            wgpu::BindingResource::TextureView(textures.volume),
            levels.as_entire_binding(),
            wgpu::BindingResource::TextureView(probes),
        ];
        let many = lights.many.as_ref().unwrap_or(&self.not_many);
        let many = (MANY_LAMPS..).zip(many.iter().map(|it| it.as_entire_binding()));
        let entries: Vec<_> = (0..)
            .zip(resources)
            .chain(many)
            .chain([(FLAT_SHADOWS, wgpu::BindingResource::TextureView(textures.flat))])
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let layout = &self.layout;
        device.create_bind_group(&wgpu::BindGroupDescriptor { label, layout, entries: &entries })
    }
}

/// The lamps and the rooms of a picture, in the graphics card.
struct Lights {
    lamps: wgpu::Buffer,
    tiles: wgpu::TextureView,
    rooms: wgpu::Buffer,
    /// The lamps when they are many, and their cells.
    many: Option<[wgpu::Buffer; 2]>,
}

impl Lights {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, found: &LampTiles, rooms: &[Item]) -> Self {
        let numbers = |label, contents: &[u8]| {
            let usage = wgpu::BufferUsages::UNIFORM;
            let label = Some(label);
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        let lamps = numbers("lamps", &found.lamps);
        let rooms = numbers("rooms", &reflections::room_bytes(rooms));
        let (width, height) = found.size;
        let descriptor = wgpu::TextureDescriptor {
            label: Some("lamps of each tile"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        let order = wgpu::util::TextureDataOrder::LayerMajor;
        let tiles = device.create_texture_with_data(queue, &descriptor, order, &found.tiles);
        Self { lamps, tiles: tiles.create_view(&Default::default()), rooms, many: None }
    }
}

/// The binding of the lamps when they are many. The one of their cells goes after it.
const MANY_LAMPS: u32 = 14;
/// The binding of the shadows of a flat level.
const FLAT_SHADOWS: u32 = 16;

fn many_buffers(device: &wgpu::Device, many: &ManyLamps) -> [wgpu::Buffer; 2] {
    [&many.lamps, &many.cells].map(|contents| {
        let (label, usage) = (Some("many lamps"), wgpu::BufferUsages::STORAGE);
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
    })
}

/// The lamps of a frame, or those of `kept` with their shadows.
fn tiles_of(
    frame: &Frame,
    (kept, flat): (Option<&KeptLamps>, &FlatMaps),
    matrix: Option<Mat4>,
    eye: Vec3,
    size: (u32, u32),
) -> LampTiles {
    let lamps = kept.map_or(&frame.lamps, |kept| &kept.lamps);
    LampTiles::new(lamps, kept.map(|kept| &kept.shadows[..]), &flat.rows, matrix, eye, size)
}

/// Fog that leaves 5 % of what is behind it, as the exponent of e.
const NEARLY_HIDDEN: f32 = 3.0;

/// How much a view that no other follows is moved, what the last one saw, its pixels, which only the light
/// in the fog needs, and nothing that matters.
const STILL: ([f32; 2], Mat4, (u32, u32), Vec4) = ([0.0; 2], Mat4::ZERO, (0, 0), Vec4::ZERO);

/// How far the cells of the light in the fog go, for each metre that it lets see.
const CELLS_REACH: f32 = 1.5;

/// The shader's `View`.
fn view_bytes(
    matrix: Mat4,
    camera: &Camera,
    ([has_grid, has_contact, has_mirrors], rooms, resolution): ([bool; 3], f32, f32),
    (shift, last, (width, height), matters): ([f32; 2], Mat4, (u32, u32), Vec4),
    (frame, maps): (&Frame, &[ShadowMap]),
) -> Vec<u8> {
    let Frame { sun, sky, fog, background, lamps, .. } = frame;
    let direction = Vec3::from(sun.direction).normalize_or_zero();
    let (color, ambient) = (Vec3::from(sun.color), Vec3::from(sun.ambient));
    let mut numbers = matrix.to_cols_array().to_vec();
    numbers.extend(eye_of(camera));
    let thickness = fog.as_ref().map_or(0.0, |fog| NEARLY_HIDDEN / fog.visibility);
    let thinning = fog.as_ref().and_then(|fog| fog.height).map_or(0.0, f32::recip);
    let is_lit = fog.as_ref().is_some_and(|fog| fog.lit);
    let fog_color = fog.as_ref().and_then(|fog| fog.color.or(fog.lit.then_some([1.0; 3])));
    let fog_color = fog_color.or(sky.as_ref().map(|sky| sky.horizon)).unwrap_or(*background);
    numbers.extend(Vec3::from(camera.position).extend(thickness).to_array());
    numbers.extend(Vec3::from(fog_color).extend(thinning).to_array());
    numbers.extend(direction.extend(f32::from(u8::from(has_grid))).to_array());
    numbers.extend(color.extend(maps.len() as f32).to_array());
    numbers.extend(ambient.extend(f32::from(u8::from(sky.is_some()))).to_array());
    let colors = sky.as_ref().map_or([*background; 3], |sky| [sky.top, sky.horizon, sky.ground]);
    let is = |it| f32::from(u8::from(it));
    for (color, last) in colors.into_iter().zip([is(!lamps.is_empty()), is(has_contact), rooms]) {
        numbers.extend(Vec3::from(color).extend(last).to_array());
    }
    let map = |index| maps.get(index);
    numbers.extend(
        (0..MAPS).flat_map(|it| map(it).map_or(Mat4::IDENTITY, |map| map.matrix).to_cols_array()),
    );
    numbers.extend((0..MAPS).map(|it| map(it).map_or(0.0, |map| map.pixel)));
    numbers.extend([map(0).map_or(0.0, |map| map.soft), resolution]);
    numbers.extend(shift);
    numbers.extend(last.to_cols_array());
    // A room has no cells.
    let lit = if width == 0 { -1.0 } else { 1.0 };
    let reach = fog.as_ref().map_or(1.0, |fog| (fog.visibility * CELLS_REACH).min(FAR_METRES));
    numbers.extend([if is_lit { lit } else { 0.0 }, reach, width as f32, height as f32]);
    numbers.extend(matters.to_array());
    let exposure = frame.look.as_ref().map_or(1.0, |look| look.exposure);
    numbers.extend([is(has_mirrors), exposure, 0.0, 0.0]);
    let rain = frame.look.as_ref().and_then(|look| look.rain);
    // Only the picture reads it, so it may begin again without a jump that matters.
    let seconds = (frame.tick as f64 * f64::from(frame.tick_seconds) % 3600.0) as f32;
    numbers.extend(rain.map_or([0.0; 4], |rain| [rain.wet, rain.falling, seconds, 0.0]));
    to_bytes(&numbers)
}

/// Takes the place of what is around the camera when nobody asks for it.
fn no_world(device: &wgpu::Device) -> Around {
    let levels = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("levels"),
        // They are zeros.
        size: 16_u64.saturating_mul(ALL_LEVELS as u64),
        usage: wgpu::BufferUsages::UNIFORM,
        mapped_at_creation: false,
    });
    (levels, create_step(device, LIGHT, (1, 1)))
}

pub(crate) fn create_map(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("shadows"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
