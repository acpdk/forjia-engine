use forja_schema::Text;
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::letters::{Letters, OUTLINE, Square};

const NUMBERS: usize = 12;
const LAYOUT: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2
];

/// Draws letters over a finished picture.
pub(crate) struct Texts(wgpu::RenderPipeline);

impl Texts {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = crate::log_made::module(device, wgpu::ShaderModuleDescriptor {
            label: Some("texts"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(include_str!("letters.wgsl"), include_str!("text.wgsl")).into(),
            ),
        });
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let write_mask = wgpu::ColorWrites::ALL;
        Self(crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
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
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask })],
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
        if numbers.is_empty() {
            return;
        }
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
        self.draw_letters(device, &mut pass, letters, &numbers);
    }

    /// Draws the numbers that [`letter`] gave.
    pub(crate) fn draw_letters(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        letters: &Letters,
        numbers: &[f32],
    ) {
        let Some(view) = letters.view().filter(|_| !numbers.is_empty()) else { return };
        let count = numbers.len() / NUMBERS;
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("texts"),
            contents: &to_bytes(numbers),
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
        pass.set_pipeline(&self.0);
        pass.set_bind_group(0, &bindings, &[]);
        pass.set_vertex_buffer(0, places.slice(..));
        pass.draw(0..4, 0..u32::try_from(count).unwrap_or(u32::MAX));
    }
}

/// Where a text is, in the pixels of what it is drawn on.
pub(crate) struct Spot {
    pub(crate) place: [f32; 2],
    /// Height of a line.
    pub(crate) size: f32,
    pub(crate) window: [f32; 2],
    /// Whether no pixel is half covered.
    pub(crate) keeps_pixels: bool,
}

impl Spot {
    /// The shader's `Letter` of each square, first of what goes around them.
    pub(crate) fn letters(
        &self,
        squares: &[Square],
        color: [f32; 3],
        outline: Option<[f32; 3]>,
    ) -> Vec<f32> {
        let around = outline
            .into_iter()
            .flat_map(|color| squares.iter().flat_map(move |it| self.letter(it, color, OUTLINE)));
        around.chain(squares.iter().flat_map(|it| self.letter(it, color, 0.0))).collect()
    }

    fn letter(&self, square: &Square, [r, g, b]: [f32; 3], grown: f32) -> [f32; NUMBERS] {
        let Self { place: [left, top], size, window: [width, height], keeps_pixels } = *self;
        let [right, below] = square.start;
        let mut start = [left + right * size, top + below * size];
        if keeps_pixels {
            start = start.map(f32::round);
        }
        let ([x, y], [aside, under]) = (start, square.corner);
        let (x, y, side) = (x + aside * size, y + under * size, square.side * size);
        let softness = if keeps_pixels { 0.0 } else { 1.0 };
        [x, y, side, r, g, b, square.place, size, grown * size, softness, width, height]
    }
}

fn lay(letters: &Letters, text: &Text, window: [f32; 2], keeps_pixels: bool) -> Vec<f32> {
    let [width, height] = window;
    let shorter = width.min(height);
    let shares = text.place.shares();
    let [across, down] = shares;
    let inwards = |share: f32| if share > 0.5 { -shorter } else { shorter };
    let [x, y] = text.offset;
    let place = [across * width + x * inwards(across), down * height + y * inwards(down)];
    let squares = letters.lay(&text.font, &text.text, shares);
    Spot { place, size: text.size * shorter, window, keeps_pixels }.letters(
        &squares,
        text.color,
        text.outline,
    )
}
