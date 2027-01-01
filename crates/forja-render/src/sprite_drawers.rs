//! The pipelines of sprites and tile maps.

use std::cell::LazyCell;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use forja_schema::Blend;

use crate::bodies::Bodies;
use crate::device::Device;
use crate::paints::{Mix, Painters};
use crate::past::Moves;
use crate::sprite_sheets::SheetLayouts;
use crate::sprites::NUMBERS;
use crate::view::{LatePipeline, Stage};

const PIXELS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite_flat.wgsl"),
    include_str!("sprite.wgsl")
);
const SMOOTH: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite_flat.wgsl"),
    include_str!("sprite_smooth.wgsl")
);
const THICK_PIXELS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite_thick_pixels.wgsl"),
    include_str!("sprite_thick.wgsl")
);
const THICK_SMOOTH: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite_thick_smooth.wgsl"),
    include_str!("sprite_thick.wgsl")
);

/// What decides which pipelines draw an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kind {
    /// Whether its sheet is smooth, and not of pixels.
    pub(crate) is_smooth: bool,
    /// Whether it is a map. A sprite does not pay for looking for its tile in each pixel.
    pub(crate) has_tiles: bool,
}

/// What draws one kind of images.
pub(crate) struct Drawers {
    /// What hides everything behind it.
    solid: BTreeMap<Stage, LatePipeline>,
    /// What is mixed with what is behind.
    painters: Painters,
}

pub(crate) struct AllDrawers {
    /// First those in pixels and then the smooth ones, and of each first sprites and then maps.
    flat: [[Drawers; 2]; 2],
    /// Those with thickness, which hide everything behind them.
    thick: [BTreeMap<Stage, LatePipeline>; 2],
}

impl AllDrawers {
    pub(crate) fn new(
        device: &Device,
        view: &wgpu::BindGroupLayout,
        sheets: &SheetLayouts,
        tiles: &wgpu::BindGroupLayout,
    ) -> Self {
        let layout_of = |label, sheet| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(view), Some(sheet), Some(tiles)],
                immediate_size: 0,
            })
        };
        let of = |label, source, sheet, stages: &[Stage]| {
            let layout = layout_of(label, sheet);
            let program = Program::new(device, (label, source), layout, &IMAGE);
            [false, true].map(|has_tiles| Drawers {
                solid: stages
                    .iter()
                    .map(|stage| (*stage, program.late((*stage, has_tiles, None))))
                    .collect(),
                painters: {
                    let late = |stage, blend| program.late((stage, has_tiles, Some(blend)));
                    Painters::new(late).with_bounces(late)
                },
            })
        };
        let all = [
            Stage::Picture,
            Stage::Around,
            Stage::Flat,
            Stage::Blockers,
            Stage::Backs,
            Stage::Room,
            Stage::Depth,
            Stage::Shadows,
            Stage::Moved,
        ];
        let thick = |label, source, sheet| {
            let program = Program::new(device, (label, source), layout_of(label, sheet), &BODY);
            // Its file says how it takes light.
            let program = Program { share: "", ..program };
            all.map(|stage| (stage, program.late((stage, false, None)))).into()
        };
        Self {
            flat: [
                of("sprites", PIXELS, &sheets.pixels, &all),
                of("smooth sprites", SMOOTH, &sheets.smooth, &[Stage::Shadows]),
            ],
            thick: [
                thick("thick sprites", THICK_PIXELS, &sheets.pixels),
                thick("thick smooth sprites", THICK_SMOOTH, &sheets.smooth),
            ],
        }
    }

    /// For drawings with thickness.
    pub(crate) fn thick(&self, is_smooth: bool) -> &BTreeMap<Stage, LatePipeline> {
        let [pixels, smooth] = &self.thick;
        if is_smooth { smooth } else { pixels }
    }

    pub(crate) fn of(&self, kind: Kind) -> &Drawers {
        let [pixels, smooth] = &self.flat;
        let [sprites, maps] = if kind.is_smooth { smooth } else { pixels };
        if kind.has_tiles { maps } else { sprites }
    }
}

impl Drawers {
    /// Nothing when nothing of its kind is drawn in that stage.
    pub(crate) fn solid(&self, stage: Stage) -> Option<&LatePipeline> {
        self.solid.get(&stage)
    }

    pub(crate) fn painted(&self, stage: Stage, mix: Mix) -> &LatePipeline {
        self.painters.get(stage, mix)
    }

    /// Makes now what a game is going to need, and not in the middle of it.
    pub(crate) fn get_ready(&self, blends: &[Blend]) {
        // One of a rare look comes later.
        for stage in [Stage::Picture, Stage::Depth, Stage::Shadows, Stage::Moved] {
            self.solid(stage).map(LazyCell::force);
        }
        for blend in [Blend::Over].iter().chain(blends) {
            self.painters.get_ready(Mix::of(*blend));
        }
    }
}

/// What a shader reads of each corner of an image.
pub(crate) struct Corners {
    /// Its functions for each corner in a picture, and for how it moved.
    pub(crate) entry_points: [&'static str; 2],
    pub(crate) buffer: wgpu::VertexBufferLayout<'static>,
    /// What only the second function reads.
    pub(crate) moves: wgpu::VertexBufferLayout<'static>,
    /// The body that each place has, if it is not made of the four corners.
    pub(crate) body: Option<wgpu::VertexBufferLayout<'static>>,
    pub(crate) topology: wgpu::PrimitiveTopology,
}

/// The four corners of a sprite or a map.
const IMAGE: Corners = Corners {
    entry_points: ["vertex", "vertex_moved"],
    buffer: wgpu::VertexBufferLayout {
        array_stride: size_of::<[f32; NUMBERS]>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32,
            5 => Float32x2, 6 => Float32, 7 => Float32x2, 8 => Float32x2, 9 => Float32
        ],
    },
    moves: Moves::LAYOUT,
    body: None,
    topology: wgpu::PrimitiveTopology::TriangleStrip,
};

/// A sprite with thickness, whose corners are in [`Bodies`].
static BODY: Corners = Corners {
    body: Some(Bodies::LAYOUT),
    topology: wgpu::PrimitiveTopology::TriangleList,
    ..IMAGE
};

/// The stage, whether it has tiles and, for what is mixed with what is behind, how.
pub(crate) type Look = (Stage, bool, Option<wgpu::BlendState>);

/// A shader, compiled when something first needs it, and what it binds.
pub(crate) struct Program {
    device: Device,
    label: &'static str,
    source: &'static str,
    /// How it takes light, as in [`Stage::SHARE`].
    share: &'static str,
    layout: wgpu::PipelineLayout,
    shader: Arc<OnceLock<wgpu::ShaderModule>>,
    corners: &'static Corners,
}

impl Program {
    pub(crate) fn new(
        device: &Device,
        (label, source): (&'static str, &'static str),
        layout: wgpu::PipelineLayout,
        corners: &'static Corners,
    ) -> Self {
        Self {
            device: device.clone(),
            label,
            source,
            share: Stage::SHARE,
            layout,
            shader: Arc::default(),
            corners,
        }
    }

    pub(crate) fn late(&self, look: Look) -> LatePipeline {
        let (device, layout, shader) =
            (self.device.clone(), self.layout.clone(), Arc::clone(&self.shader));
        let (label, source, corners) = (self.label, (self.share, self.source), self.corners);
        LatePipeline::new(Box::new(move || {
            let shader = shader.get_or_init(|| {
                let (share, source) = source;
                let source = Stage::source_with(share, Stage::ALONE, source);
                Stage::compile_whole(&device, label, source)
            });
            create_pipeline(&device, (&layout, shader, corners), look)
        }))
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    (layout, shader, corners): (&wgpu::PipelineLayout, &wgpu::ShaderModule, &Corners),
    (stage, has_tiles, blend): Look,
) -> wgpu::RenderPipeline {
    let entry_point = if blend.is_some() { "fragment_painted" } else { stage.entry_point() };
    let constants = [("HAS_TILES", f64::from(u8::from(has_tiles)))];
    let constants = [&constants, stage.options().constants].concat();
    let options = wgpu::PipelineCompilationOptions { constants: &constants, ..stage.options() };
    let targets = stage.targets(blend);
    let (is_moved, [seen, moved]) = (stage == Stage::Moved, corners.entry_points);
    crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
        label: Some("sprites"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if is_moved { moved } else { seen }),
            compilation_options: options.clone(),
            buffers: &[
                Some(corners.buffer.clone()),
                is_moved.then(|| corners.moves.clone()),
                corners.body.clone(),
            ],
        },
        primitive: wgpu::PrimitiveState { topology: corners.topology, ..Default::default() },
        depth_stencil: stage.depth(blend.is_none()),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry_point),
            compilation_options: options,
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
