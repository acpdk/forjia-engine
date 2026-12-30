use forja_schema::{MaterialCorners, Shape};
use wgpu::util::DeviceExt;

use crate::coats::ago_of;
use crate::frame::item_bytes;
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Places, Sight};
use crate::view::{LatePipeline, Stage, Views};
use crate::{Item, bends};

/// Triangles of a shape that is as much work as a box.
const TRIANGLES_OF_WORK: u32 = 1_000;
const BYTES_PER_ITEM: u64 = 56;
const VERTICES_PER_BOX: u32 = 36;
/// Bands, slices and vertices of each patch in `shape.wgsl`.
const VERTICES_PER_ROUND_ITEM: u32 = 13 * 24 * 6;

/// Draws boxes, balls and capsules.
pub(crate) struct Items {
    picture: wgpu::RenderPipeline,
    around: LatePipeline,
    flat: LatePipeline,
    room: LatePipeline,
    depth: wgpu::RenderPipeline,
    shadows: wgpu::RenderPipeline,
    moved: wgpu::RenderPipeline,
    shiny: LatePipeline,
}

/// The items of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    /// What `places` has: the boxes and then the round items.
    pub(crate) things: Places,
    boxes: u32,
    /// How many vertices each one has, when they bend.
    vertices: Option<Vec<u32>>,
    pub(crate) moves: Option<Moves>,
}

impl Items {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(
            device,
            "items",
            concat!(
                include_str!("moved.wgsl"),
                include_str!("shape.wgsl"),
                include_str!("item.wgsl")
            ),
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("items"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        let pipeline = |stage| create_pipeline(device, &layout, &shader, stage, false);
        let late = |stage| {
            let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
            LatePipeline::new(Box::new(move || {
                create_pipeline(&device, &layout, &shader, stage, false)
            }))
        };
        Self {
            picture: pipeline(Stage::Picture),
            around: late(Stage::Around),
            flat: late(Stage::Flat),
            room: late(Stage::Room),
            depth: pipeline(Stage::Depth),
            shadows: pipeline(Stage::Shadows),
            moved: pipeline(Stage::Moved),
            shiny: late(Stage::Shiny),
        }
    }

    pub(crate) fn prepare(device: &wgpu::Device, items: &[Item], past: Option<&Past>) -> Prepared {
        let (boxes, round): (Vec<&Item>, Vec<&Item>) =
            items.iter().partition(|item| item.shape == Shape::Box);
        let all = boxes.iter().chain(&round).map(|item| (*item, 0));
        Prepared::new(device, all, (boxes.len(), None, 0.0), past)
    }

    /// The first group of bindings is already there. Only what is in `sight`.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared,
        sight: &Sight,
    ) {
        if prepared.is_empty(stage) {
            return;
        }
        pass.set_pipeline(match stage {
            Stage::Picture => &self.picture,
            Stage::Around => &self.around,
            Stage::Flat => &self.flat,
            Stage::Room => &self.room,
            Stage::Depth => &self.depth,
            Stage::Shadows => &self.shadows,
            Stage::Moved => &self.moved,
            Stage::Shiny if crate::sparse::is_on() => &self.shiny,
            Stage::Shiny => return,
        });
        prepared.draw(pass, stage, sight);
    }
}

impl Prepared {
    /// `items` has first so many `boxes` and then the round ones, each with a number that changes with
    /// what else it shows. With `corners` they bend, as they do `seconds` after the game began.
    pub(crate) fn new<'a>(
        device: &wgpu::Device,
        items: impl Iterator<Item = (&'a Item, u64)>,
        (boxes, corners, seconds): (usize, Option<&MaterialCorners>, f32),
        past: Option<&Past>,
    ) -> Self {
        let (mut things, mut steps) = (Places::default(), Steps::default());
        let mut vertices = Vec::new();
        // One that bends with the time is not where it was, even if its item is.
        let bends = corners.is_some() && ago_of(past, seconds) != 0.0;
        for (item, mark) in items {
            let mut ball = Ball::around(item);
            ball.radius += corners.map_or(0.0, |it| it.reach);
            things.push(&item_bytes(item), ball, mark);
            if let Some(corners) = corners {
                let count = bends::vertices_of(corners, item);
                things.set_work((count / 3 / TRIANGLES_OF_WORK).saturating_add(1));
                vertices.push(count);
            }
            steps.push(past, item, bends);
        }
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("items"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let boxes = u32::try_from(boxes).unwrap_or(u32::MAX);
        let vertices = corners.map(|_| vertices);
        Self { places, things, boxes, vertices, moves: steps.finish(device) }
    }

    /// Whether there is nothing to draw.
    pub(crate) fn is_empty(&self, stage: Stage) -> bool {
        self.things.count() == 0 || (stage == Stage::Moved && self.moves.is_none())
    }

    /// The same for the picture, whatever is in sight, when there is one alone.
    pub(crate) fn draw_all(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.places.slice(..));
        let own = self.vertices.as_ref().and_then(|it| it.first().copied());
        let usual = if self.boxes > 0 { VERTICES_PER_BOX } else { VERTICES_PER_ROUND_ITEM };
        pass.draw(0..own.unwrap_or(usual), 0..1);
    }

    /// Everything but the corners is already there.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, stage: Stage, sight: &Sight) {
        let moves = self.moves.as_ref().filter(|_| stage == Stage::Moved);
        pass.set_vertex_buffer(0, self.places.slice(..));
        if let Some(moves) = moves {
            pass.set_vertex_buffer(1, moves.buffer.slice(..));
        }
        if let Some(vertices) = &self.vertices {
            let seen = self.things.seen(0..self.things.count(), sight);
            let seen = moves.map_or_else(|| seen.clone(), |moves| moves.among(seen.clone()));
            for place in seen.into_iter().flatten() {
                let count = vertices.get(place as usize).copied().unwrap_or_default();
                pass.draw(0..count, place..place.saturating_add(1));
            }
            return;
        }
        let round = self.boxes..self.things.count();
        for (range, corners) in
            [(0..self.boxes, VERTICES_PER_BOX), (round, VERTICES_PER_ROUND_ITEM)]
        {
            let seen = self.things.seen(range, sight);
            for seen in moves.map_or_else(|| seen.clone(), |moves| moves.among(seen.clone())) {
                pass.draw(0..corners, seen);
            }
        }
    }
}

/// With `has_holes` its shadow needs the shader for each pixel.
pub(crate) fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
    has_holes: bool,
) -> wgpu::RenderPipeline {
    let targets = stage.targets(None);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("items"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(stage.vertex_entry_point()),
            compilation_options: stage.options(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: BYTES_PER_ITEM,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3, 1 => Float32x4, 2 => Float32x3, 3 => Float32x3, 4 => Float32
                    ],
                }),
                (stage == Stage::Moved).then_some(Moves::LAYOUT),
            ],
        },
        primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
        depth_stencil: stage.depth(true),
        multisample: Default::default(),
        fragment: (has_holes || !matches!(stage, Stage::Depth | Stage::Shadows)).then_some(
            wgpu::FragmentState {
                module: shader,
                entry_point: Some(stage.entry_point()),
                compilation_options: stage.options(),
                targets: &targets,
            },
        ),
        multiview_mask: None,
        cache: None,
    })
}
