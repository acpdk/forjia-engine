use forja_schema::TouchMark;
use glam::Vec2;
use wgpu::util::DeviceExt;

use crate::letters::Letters;
use crate::painter::Painter;
use crate::texts::{Spot, Texts};

/// How visible the inside of a mark is, free and held.
const INSIDE: [f32; 2] = [0.1, 0.35];
/// Radius of the knob of a stick, in radii of the stick.
const KNOB_SIZE: f32 = 0.4;
/// How far the letters reach from the middle, in radii of the button or the knob.
const LETTERS_REACH: f32 = 0.75;
const NUMBERS: usize = 9;
const LAYOUT: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32, 2 => Float32, 3 => Float32x2, 4 => Float32, 5 => Float32x2
];

/// Draws the buttons and sticks of a touch screen over a finished picture, in the pixels of the
/// window. They are not part of the picture: a capture has them only when asked.
pub(crate) struct Marks {
    pipeline: wgpu::RenderPipeline,
    texts: Texts,
}

impl Marks {
    /// An sRGB format shows them much lighter (E72).
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = crate::log_made::module(device, wgpu::include_wgsl!("marks.wgsl"));
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let write_mask = wgpu::ColorWrites::ALL;
        let pipeline = crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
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
        Self { pipeline, texts: Texts::new(device, format) }
    }

    /// Draws in the pass that shows the picture: a phone would copy the whole window for another.
    pub(crate) fn draw(
        &self,
        Painter { device, queue, letters, .. }: &Painter,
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

        let labels = marks.iter().filter_map(|mark| mark.label.as_ref());
        let texts: Vec<_> = labels.map(|label| (&label.font, &label.text)).collect();
        letters.keep(device, queue, &texts);
        let numbers: Vec<_> =
            marks.iter().flat_map(|mark| letters_of(mark, letters, size)).collect();
        self.texts.draw_letters(device, pass, letters, &numbers);
    }
}

/// What a mark says, white with a dark line around it, to be read on any picture.
fn letters_of(mark: &TouchMark, letters: &Letters, window: [f32; 2]) -> Vec<f32> {
    let Some(label) = &mark.label else { return Vec::new() };
    let squares = letters.lay(&label.font, &label.text, [0.5; 2]);
    // The first letter of the widest line and those of the first line are the furthest.
    let half = |axis: usize| {
        let starts = squares.iter().filter_map(|it| it.start.get(axis));
        starts.fold(0.0_f32, |most, start| most.max(-start))
    };
    let ([x, y], [knob_x, knob_y]) = (mark.centre, mark.knob.unwrap_or_default());
    let radius = if mark.knob.is_some() { mark.radius * KNOB_SIZE } else { mark.radius };
    let place = [x + knob_x * mark.radius, y + knob_y * mark.radius];
    let size = LETTERS_REACH * radius / Vec2::new(half(0), half(1)).length().max(0.5);
    Spot { place, size, window, keeps_pixels: false }.letters(&squares, [1.0; 3], Some([0.0; 3]))
}

/// The shader's `Mark`.
fn numbers_of(mark: &TouchMark, [width, height]: [f32; 2]) -> [f32; NUMBERS] {
    let [free, held] = INSIDE;
    let inside = if mark.is_held { held } else { free };
    let ([x, y], [knob_x, knob_y]) = (mark.centre, mark.knob.unwrap_or_default());
    let knob_size = if mark.knob.is_some() { KNOB_SIZE } else { 0.0 };
    [x, y, mark.radius, inside, knob_x, knob_y, knob_size, width, height]
}
