use forja_schema::TouchMark;
use wgpu::util::DeviceExt;

/// How visible the inside of a mark is, free and held.
const INSIDE: [f32; 2] = [0.1, 0.35];
/// Radius of the knob of a stick, in radii of the stick.
const KNOB_SIZE: f32 = 0.4;
const NUMBERS: usize = 9;
const LAYOUT: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32, 2 => Float32, 3 => Float32x2, 4 => Float32, 5 => Float32x2
];

/// Draws the buttons and sticks of a touch screen over a finished picture, in the pixels of the
/// window. They are not part of the picture: a capture never has them.
pub(crate) struct Marks {
    pipeline: wgpu::RenderPipeline,
}

impl Marks {
    /// An sRGB format shows them much lighter (E72).
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("marks.wgsl"));
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let write_mask = wgpu::ColorWrites::ALL;
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("marks"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<[f32; NUMBERS]>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &LAYOUT,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline }
    }

    /// Draws in the pass that shows the picture: a phone would copy the whole window for another.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        marks: &[TouchMark],
        window: wgpu::Extent3d,
    ) {
        if marks.is_empty() {
            return;
        }
        let size = [window.width as f32, window.height as f32];
        let numbers: Vec<_> = marks.iter().flat_map(|mark| numbers_of(mark, size)).collect();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("marks"),
            contents: &numbers.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::VERTEX,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..4, 0..u32::try_from(marks.len()).unwrap_or(u32::MAX));
    }
}

/// The shader's `Mark`.
fn numbers_of(mark: &TouchMark, [width, height]: [f32; 2]) -> [f32; NUMBERS] {
    let [free, held] = INSIDE;
    let inside = if mark.is_held { held } else { free };
    let ([x, y], [knob_x, knob_y]) = (mark.centre, mark.knob.unwrap_or_default());
    let knob_size = if mark.knob.is_some() { KNOB_SIZE } else { 0.0 };
    [x, y, mark.radius, inside, knob_x, knob_y, knob_size, width, height]
}
