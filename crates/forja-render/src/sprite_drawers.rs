//! The pipelines of sprites and tile maps.

use std::cell::LazyCell;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use forja_schema::Blend;

use crate::paints::{Mix, Painters};
use crate::past::Moves;
use crate::sprite_sheets::SheetLayouts;
use crate::sprites::NUMBERS;
use crate::view::{LatePipeline, Stage};

const PIXELS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite.wgsl")
);
const SMOOTH: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite_smooth.wgsl")
);

/// Those in which what hides everything behind it is drawn.
pub(crate) const STAGES: [Stage; 6] =
    [Stage::Picture, Stage::Around, Stage::Room, Stage::Depth, Stage::Shadows, Stage::Moved];
/// What is smooth is always mixed with what is behind, and only its shadow is solid.
pub(crate) const SMOOTH_STAGES: [Stage; 1] = [Stage::Shadows];

/// What a shader reads of each corner of an image.
pub(crate) struct Corners {
    /// Its functions for each corner in a picture, and for how it moved.
    pub(crate) entry_points: [&'static str; 2],
    pub(crate) buffer: wgpu::VertexBufferLayout<'static>,
    /// What only the second function reads.
    pub(crate) moves: wgpu::VertexBufferLayout<'static>,
    pub(crate) topology: wgpu::PrimitiveTopology,
}

/// The four corners of a sprite or a map.
static IMAGE: Corners = Corners {
    entry_points: ["vertex", "vertex_moved"],
    buffer: wgpu::VertexBufferLayout {
        array_stride: size_of::<[f32; NUMBERS]>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32,
            5 => Float32x2, 6 => Float32, 8 => Float32x2
        ],
    },
    moves: Moves::LAYOUT,
    topology: wgpu::PrimitiveTopology::TriangleStrip,
};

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

/// First those in pixels and then the smooth ones, and of each first sprites and then maps.
pub(crate) struct AllDrawers([[Drawers; 2]; 2]);

impl AllDrawers {
    pub(crate) fn new(
        device: &wgpu::Device,
        view: &wgpu::BindGroupLayout,
        sheets: &SheetLayouts,
        tiles: &wgpu::BindGroupLayout,
    ) -> Self {
        let of = |name, sheet, stages| {
            let program = Program::new(device, name, [view, sheet, tiles], &IMAGE);
            [false, true].map(|has_tiles| program.drawers(stages, has_tiles))
        };
        Self([
            of(("sprites", PIXELS), &sheets.pixels, &STAGES),
            of(("smooth sprites", SMOOTH), &sheets.smooth, &SMOOTH_STAGES),
        ])
    }

    pub(crate) fn of(&self, kind: Kind) -> &Drawers {
        let Self([pixels, smooth]) = self;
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

/// The stage, whether it has tiles and, for what is mixed with what is behind, how.
type Look = (Stage, bool, Option<wgpu::BlendState>);

/// A shader, compiled when something first needs it, and what it binds.
pub(crate) struct Program {
    device: wgpu::Device,
    label: &'static str,
    source: &'static str,
    layout: wgpu::PipelineLayout,
    shader: Arc<OnceLock<wgpu::ShaderModule>>,
    corners: &'static Corners,
}

impl Program {
    /// `layouts` are those of the view, the sheet and the tiles.
    pub(crate) fn new(
        device: &wgpu::Device,
        (label, source): (&'static str, &'static str),
        layouts: [&wgpu::BindGroupLayout; 3],
        corners: &'static Corners,
    ) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &layouts.map(Some),
            immediate_size: 0,
        });
        Self { device: device.clone(), label, source, layout, shader: Arc::default(), corners }
    }

    /// What hides everything behind it is only drawn in `stages`.
    pub(crate) fn drawers(&self, stages: &[Stage], has_tiles: bool) -> Drawers {
        let solid = stages.iter().map(|stage| (*stage, self.late((*stage, has_tiles, None))));
        Drawers {
            solid: solid.collect(),
            painters: Painters::new(|stage, blend| self.late((stage, has_tiles, Some(blend)))),
        }
    }

    fn late(&self, look: Look) -> LatePipeline {
        let (device, layout, shader) =
            (self.device.clone(), self.layout.clone(), Arc::clone(&self.shader));
        let (label, source, corners) = (self.label, self.source, self.corners);
        LatePipeline::new(Box::new(move || {
            let shader = shader.get_or_init(|| Stage::compile(&device, label, source));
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
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sprites"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if is_moved { moved } else { seen }),
            compilation_options: options.clone(),
            buffers: &[Some(corners.buffer.clone()), is_moved.then(|| corners.moves.clone())],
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
