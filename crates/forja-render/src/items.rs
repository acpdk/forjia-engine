use wgpu::util::DeviceExt;

use crate::Item;
use crate::frame::item_bytes;
use crate::view::{Stage, Views};

const BYTES_PER_ITEM: u64 = 56;
const VERTICES_PER_BOX: u32 = 36;
/// Bands, slices and vertices of each patch in `item.wgsl`.
const VERTICES_PER_ROUND_ITEM: u32 = 13 * 24 * 6;

/// Draws boxes, balls and capsules.
pub(crate) struct Items {
    picture: wgpu::RenderPipeline,
    depth: wgpu::RenderPipeline,
    shadows: wgpu::RenderPipeline,
}

/// The items of one picture, ready to draw.
pub(crate) struct Prepared {
    places: wgpu::Buffer,
    boxes: u32,
    round: u32,
}

impl Items {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "items", include_str!("item.wgsl"));
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("items"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        let pipeline = |stage| create_pipeline(device, &layout, &shader, stage);
        Self {
            picture: pipeline(Stage::Picture),
            depth: pipeline(Stage::Depth),
            shadows: pipeline(Stage::Shadows),
        }
    }

    pub(crate) fn prepare(device: &wgpu::Device, items: &[Item]) -> Prepared {
        let (bytes, boxes, round) = item_bytes(items);
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("items"),
            contents: &bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        Prepared { places, boxes, round }
    }

    /// The first group of bindings is already there.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        Prepared { places, boxes, round }: &Prepared,
    ) {
        let count = boxes.saturating_add(*round);
        if count == 0 {
            return;
        }
        pass.set_pipeline(match stage {
            Stage::Picture => &self.picture,
            Stage::Depth => &self.depth,
            Stage::Shadows => &self.shadows,
        });
        pass.set_vertex_buffer(0, places.slice(..));
        pass.draw(0..VERTICES_PER_BOX, 0..*boxes);
        pass.draw(0..VERTICES_PER_ROUND_ITEM, *boxes..count);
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
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_PER_ITEM,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3, 1 => Float32x4, 2 => Float32x3, 3 => Float32x3, 4 => Float32
                ],
            })],
        },
        primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
        depth_stencil: stage.depth(true),
        multisample: Default::default(),
        fragment: (stage == Stage::Picture).then_some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
