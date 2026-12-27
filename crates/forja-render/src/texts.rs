use forja_schema::Text;
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::letters::{Letters, OUTLINE, Square};
use crate::painter::COLOR;

const NUMBERS: usize = 12;
const LAYOUT: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2
];

/// Draws the letters over a finished picture.
pub(crate) struct Texts(wgpu::RenderPipeline);

impl Texts {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("texts"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("letters.wgsl"), include_str!("text.wgsl")).into(),
            ),
        });
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let write_mask = wgpu::ColorWrites::ALL;
        Self(device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("texts"),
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
                targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask })],
            }),
            multiview_mask: None,
            cache: None,
        }))
    }

    /// Draws `texts` over `picture`. With `keeps_pixels` no pixel is half covered.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (letters, texts): (&Letters, &[Text]),
        (picture, keeps_pixels): (&wgpu::Texture, bool),
    ) {
        let size = [picture.width() as f32, picture.height() as f32];
        let numbers: Vec<f32> =
            texts.iter().flat_map(|text| lay(letters, text, size, keeps_pixels)).collect();
        let Some(view) = letters.view().filter(|_| !numbers.is_empty()) else { return };
        let count = numbers.len() / NUMBERS;
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("texts"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("texts"),
            layout: &self.0.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("texts"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &picture.create_view(&Default::default()),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.0);
        pass.set_bind_group(0, &bindings, &[]);
        pass.set_vertex_buffer(0, places.slice(..));
        pass.draw(0..4, 0..u32::try_from(count).unwrap_or(u32::MAX));
    }
}

/// The shader's `Letter` of each one, first of what goes around them.
fn lay(letters: &Letters, text: &Text, [width, height]: [f32; 2], keeps_pixels: bool) -> Vec<f32> {
    let shorter = width.min(height);
    let size = text.size * shorter;
    let shares = text.place.shares();
    let [across, down] = shares;
    let inwards = |share: f32| if share > 0.5 { -shorter } else { shorter };
    let [x, y] = text.offset;
    let (left, top) = (across * width + x * inwards(across), down * height + y * inwards(down));
    let squares = letters.lay(&text.font, &text.text, shares);
    let softness = if keeps_pixels { 0.0 } else { 1.0 };
    let fields = |square: &Square, [r, g, b]: [f32; 3], grown: f32| {
        let [right, below] = square.start;
        let mut start = [left + right * size, top + below * size];
        if keeps_pixels {
            start = start.map(f32::round);
        }
        let ([x, y], [aside, under]) = (start, square.corner);
        [x + aside * size, y + under * size, square.side * size, r, g, b, square.place, size]
            .into_iter()
            .chain([grown * size, softness, width, height])
    };
    let around = text
        .outline
        .iter()
        .flat_map(|color| squares.iter().flat_map(|square| fields(square, *color, OUTLINE)));
    around.chain(squares.iter().flat_map(|square| fields(square, text.color, 0.0))).collect()
}
