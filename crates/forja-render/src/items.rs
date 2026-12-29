use forja_schema::Shape;
use wgpu::util::DeviceExt;

use crate::Item;
use crate::frame::item_bytes;
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Places, Sight};
use crate::view::{LatePipeline, Stage, Views};

const BYTES_PER_ITEM: u64 = 56;
const VERTICES_PER_BOX: u32 = 36;
/// Bands, slices and vertices of each patch in `item.wgsl`.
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
}

/// The items of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    /// What `places` has: the boxes and then the round items.
    pub(crate) things: Places,
    boxes: u32,
    pub(crate) moves: Option<Moves>,
}

impl Items {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(
            device,
            "items",
            concat!(include_str!("moved.wgsl"), include_str!("item.wgsl")),
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("items"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        let pipeline = |stage| create_pipeline(device, &layout, &shader, stage);
        let late = |stage| {
            let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
            LatePipeline::new(Box::new(move || create_pipeline(&device, &layout, &shader, stage)))
        };
        Self {
            picture: pipeline(Stage::Picture),
            around: late(Stage::Around),
            flat: late(Stage::Flat),
            room: late(Stage::Room),
            depth: pipeline(Stage::Depth),
            shadows: pipeline(Stage::Shadows),
            moved: pipeline(Stage::Moved),
        }
    }

    pub(crate) fn prepare(device: &wgpu::Device, items: &[Item], past: Option<&Past>) -> Prepared {
        let (boxes, round): (Vec<&Item>, Vec<&Item>) =
            items.iter().partition(|item| item.shape == Shape::Box);
        let (mut things, mut steps) = (Places::default(), Steps::default());
        for item in boxes.iter().chain(&round) {
            things.push(&item_bytes(item), Ball::around(item), 0);
            steps.push(past, item, false);
        }
        let boxes = u32::try_from(boxes.len()).unwrap_or(u32::MAX);
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("items"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        Prepared { places, things, boxes, moves: steps.finish(device) }
    }

    /// The first group of bindings is already there. Only what is in `sight`.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        Prepared { places, things, boxes, moves }: &Prepared,
        sight: &Sight,
    ) {
        let count = things.count();
        if count == 0 || (stage == Stage::Moved && moves.is_none()) {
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
            Stage::Shiny => return,
        });
        pass.set_vertex_buffer(0, places.slice(..));
        let seen = |range| match moves.as_ref().filter(|_| stage == Stage::Moved) {
            Some(moves) => moves.among(things.seen(range, sight)),
            None => things.seen(range, sight),
        };
        if let (Stage::Moved, Some(moves)) = (stage, moves) {
            pass.set_vertex_buffer(1, moves.buffer.slice(..));
        }
        for seen in seen(0..*boxes) {
            pass.draw(0..VERTICES_PER_BOX, seen);
        }
        for seen in seen(*boxes..count) {
            pass.draw(0..VERTICES_PER_ROUND_ITEM, seen);
        }
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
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
        fragment: (stage.is_lit() || stage == Stage::Moved).then_some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: stage.options(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
