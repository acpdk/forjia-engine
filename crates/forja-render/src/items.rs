use forja_schema::{MaterialCorners, Shape};
use wgpu::util::DeviceExt;

use crate::bends::Orders;
use crate::coats::ago_of;
use crate::device::Device;
use crate::frame::item_bytes;
use crate::late::{LatePipeline, Shader, get_ready};
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Places, Sight};
use crate::view::{Stage, Views};
use crate::{Item, bends};

/// Triangles of a shape that is as much work as a box.
const TRIANGLES_OF_WORK: u32 = 1_000;
const BYTES_PER_ITEM: u64 = 56;
const VERTICES_PER_BOX: u32 = 36;
/// Bands, slices and vertices of each patch in `shape.wgsl`.
const VERTICES_PER_ROUND_ITEM: u32 = 13 * 24 * 6;

/// Draws boxes, balls and capsules.
pub(crate) struct Items {
    picture: LatePipeline,
    around: LatePipeline,
    flat: LatePipeline,
    room: LatePipeline,
    depth: LatePipeline,
    shadows: LatePipeline,
    moved: LatePipeline,
}

/// The items of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    /// What `places` has: the boxes and then the round items.
    pub(crate) things: Places,
    boxes: u32,
    /// The order of the vertices of each one, when they bend.
    orders: Option<Vec<wgpu::Buffer>>,
    pub(crate) moves: Option<Moves>,
}

impl Items {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let shader = Shader::new(
            device,
            "items",
            Stage::source(concat!(
                include_str!("moved.wgsl"),
                include_str!("shape.wgsl"),
                include_str!("item.wgsl")
            )),
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("items"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        let late = |stage| {
            let (device, layout) = (device.clone(), layout.clone());
            LatePipeline::new(&shader, move |shader| {
                create_pipeline(&device, &layout, shader, stage, false)
            })
        };
        Self {
            picture: late(Stage::Picture),
            around: late(Stage::Around),
            flat: late(Stage::Flat),
            room: late(Stage::Room),
            depth: late(Stage::Depth),
            shadows: late(Stage::Shadows),
            moved: late(Stage::Moved),
        }
    }

    /// Makes now what nearly every game draws with.
    pub(crate) fn get_ready(&self, device: &Device) {
        get_ready(device, [&self.picture, &self.depth, &self.shadows, &self.moved]);
    }

    pub(crate) fn late(&self, stages: &[Stage]) -> Vec<&LatePipeline> {
        let all =
            [(Stage::Around, &self.around), (Stage::Flat, &self.flat), (Stage::Room, &self.room)];
        all.into_iter().filter(|(it, _)| stages.contains(it)).map(|(_, it)| it).collect()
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
            Stage::Shiny | Stage::Blockers | Stage::Backs => return,
        });
        prepared.draw(pass, stage, sight);
    }
}

impl Prepared {
    /// `items` has first so many `boxes` and then the round ones, each with a number that changes with
    /// what else it shows. With `bent` they bend, as they do `seconds` after the game began.
    pub(crate) fn new<'a>(
        device: &wgpu::Device,
        items: impl Iterator<Item = (&'a Item, u64)>,
        (boxes, bent, seconds): (usize, Option<(&MaterialCorners, &Orders)>, f32),
        past: Option<&Past>,
    ) -> Self {
        let (mut things, mut steps) = (Places::default(), Steps::default());
        let mut orders = Vec::new();
        // One that bends with the time is not where it was, even if its item is.
        let bends = bent.is_some() && ago_of(past, seconds) != 0.0;
        for (item, mark) in items {
            let mut ball = Ball::around(item);
            ball.radius += bent.map_or(0.0, |(it, _)| it.reach);
            things.push(&item_bytes(item), ball, mark);
            if let Some((corners, known)) = bent {
                let count = bends::vertices_of(corners, item);
                things.set_work((count / 3 / TRIANGLES_OF_WORK).saturating_add(1));
                orders.push(known.of(device, corners, item));
            }
            steps.push(past, item, bends);
        }
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("items"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let boxes = u32::try_from(boxes).unwrap_or(u32::MAX);
        let orders = bent.map(|_| orders);
        Self { places, things, boxes, orders, moves: steps.finish(device) }
    }

    /// Whether there is nothing to draw.
    pub(crate) fn is_empty(&self, stage: Stage) -> bool {
        self.things.count() == 0 || (stage == Stage::Moved && self.moves.is_none())
    }

    /// The same for the picture, whatever is in sight, when there is one alone.
    pub(crate) fn draw_all(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.places.slice(..));
        if let Some(order) = self.orders.as_ref().and_then(|it| it.first()) {
            return draw_in_order(pass, order, 0);
        }
        let usual = if self.boxes > 0 { VERTICES_PER_BOX } else { VERTICES_PER_ROUND_ITEM };
        pass.draw(0..usual, 0..1);
    }

    /// Everything but the corners is already there.
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, stage: Stage, sight: &Sight) {
        let moves = self.moves.as_ref().filter(|_| stage == Stage::Moved);
        pass.set_vertex_buffer(0, self.places.slice(..));
        if let Some(moves) = moves {
            pass.set_vertex_buffer(1, moves.buffer.slice(..));
        }
        if let Some(orders) = &self.orders {
            let seen = self.things.seen(0..self.things.count(), sight);
            let seen = moves.map_or_else(|| seen.clone(), |moves| moves.among(seen.clone()));
            for place in seen.into_iter().flatten() {
                let Some(order) = orders.get(place as usize) else { continue };
                draw_in_order(pass, order, place);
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

fn draw_in_order(pass: &mut wgpu::RenderPass<'_>, order: &wgpu::Buffer, place: u32) {
    pass.set_index_buffer(order.slice(..), wgpu::IndexFormat::Uint32);
    let count = u32::try_from(order.size() / 4).unwrap_or(u32::MAX);
    pass.draw_indexed(0..count, 0, place..place.saturating_add(1));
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
