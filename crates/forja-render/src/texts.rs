use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use forja_assets::{Font, LETTER_SIDE, Letter, LetterPicture};
use forja_schema::Text;
use half::f16;
use wgpu::util::DeviceExt;

use crate::error::RenderError;
use crate::frame::{Frame, to_bytes};
use crate::painter::COLOR;

/// Most letters of a picture, counting spaces.
pub(crate) const MAX_PICTURE_LETTERS: usize = 16_384;
/// Letters across and down in a layer of the texture.
const ACROSS: u32 = 8;
const LAYERS: u32 = 8;
/// Most different letters of a picture.
pub(crate) const MAX_DIFFERENT: u32 = ACROSS * ACROSS * LAYERS;
/// Width of the line around a letter, in heights of a line. The pictures of letters reach further.
const OUTLINE: f32 = 0.05;
const NUMBERS: usize = 12;
const LAYOUT: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x2
];

/// Draws the letters over a finished picture.
pub(crate) struct Texts {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    fonts: BTreeMap<String, Font>,
    kept: RefCell<Kept>,
}

/// The letters that were already drawn, and where they are in the texture.
#[derive(Default)]
struct Kept {
    texture: Option<wgpu::Texture>,
    letters: BTreeMap<(String, char), (Letter, u32)>,
    /// How many places of the texture are taken.
    taken: u32,
}

impl Texts {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("text.wgsl"));
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let write_mask = wgpu::ColorWrites::ALL;
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("letters"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, sampler, fonts: BTreeMap::new(), kept: RefCell::default() }
    }

    pub(crate) fn load(&mut self, fonts: &BTreeMap<String, Font>) {
        self.fonts.clone_from(fonts);
        self.kept.take();
    }

    /// Refuses a picture that would take too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        let letters = frame.texts.iter().flat_map(|text| text.text.chars());
        let count = letters.take(MAX_PICTURE_LETTERS.saturating_add(1)).count();
        if count > MAX_PICTURE_LETTERS {
            return Err(RenderError::TooManyLetters);
        }
        let letters = frame.texts.iter().flat_map(|text| {
            let font = self.font_of(text).map(|(name, _)| name);
            text.text.chars().map(move |letter| (font, letter))
        });
        let different = letters.collect::<BTreeSet<_>>().len();
        if different > MAX_DIFFERENT as usize { Err(RenderError::TooManyLetters) } else { Ok(()) }
    }

    /// Draws `texts` over `picture`. With `keeps_pixels` no pixel is half covered.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        texts: &[Text],
        (picture, keeps_pixels): (&wgpu::Texture, bool),
    ) {
        let mut kept = self.kept.borrow_mut();
        // Every letter of this picture has to be in the texture at the same time.
        if !self.fill(device, queue, &mut kept, texts) {
            *kept = Kept::default();
            self.fill(device, queue, &mut kept, texts);
        }
        let size = [picture.width() as f32, picture.height() as f32];
        let numbers: Vec<f32> =
            texts.iter().flat_map(|text| self.lay(&kept, text, size, keeps_pixels)).collect();
        let Some(texture) = kept.texture.as_ref().filter(|_| !numbers.is_empty()) else { return };
        let count = numbers.len() / NUMBERS;
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("texts"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let view = texture.create_view(&Default::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("texts"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.set_vertex_buffer(0, places.slice(..));
        pass.draw(0..4, 0..u32::try_from(count).unwrap_or(u32::MAX));
    }

    /// The font of a text, or the first one when its name is unknown, to make the mistake visible.
    fn font_of(&self, text: &Text) -> Option<(&String, &Font)> {
        self.fonts.get_key_value(&text.font).or_else(|| self.fonts.first_key_value())
    }

    /// Puts in the texture the letters that are not there. False when there is no room for them.
    fn fill(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        kept: &mut Kept,
        texts: &[Text],
    ) -> bool {
        for text in texts {
            let Some((name, font)) = self.font_of(text) else { continue };
            for letter in text.text.chars().filter(|letter| *letter != '\n') {
                let key = (name.clone(), letter);
                if kept.letters.contains_key(&key) {
                    continue;
                }
                let place = kept.taken;
                if place >= MAX_DIFFERENT {
                    return false;
                }
                let drawn = font.letter(letter);
                if let Some(picture) = &drawn.picture {
                    let texture = kept.texture.get_or_insert_with(|| create_texture(device));
                    write(queue, texture, place, picture);
                    kept.taken = place.saturating_add(1);
                }
                kept.letters.insert(key, (drawn, place));
            }
        }
        true
    }

    /// The shader's `Letter` of each one, first of what goes around them.
    fn lay(
        &self,
        kept: &Kept,
        text: &Text,
        [width, height]: [f32; 2],
        keeps_pixels: bool,
    ) -> Vec<f32> {
        let Some((name, font)) = self.font_of(text) else { return Vec::new() };
        let shorter = width.min(height);
        let size = text.size * shorter;
        let [across, down] = text.place.shares();
        let inwards = |share: f32| if share > 0.5 { -shorter } else { shorter };
        let [x, y] = text.offset;
        let lines: Vec<&str> = text.text.split('\n').collect();
        let tall = 1.0 + font.line_step() * (lines.len() as f32 - 1.0);
        let mut top = down * height + y * inwards(down) - down * tall * size;
        let mut placed = Vec::new();
        for line in lines {
            let letters: Vec<_> = line
                .chars()
                .filter_map(|letter| kept.letters.get(&(name.clone(), letter)))
                .collect();
            let wide: f32 = letters.iter().map(|(letter, _)| letter.advance).sum();
            let mut left = across * width + x * inwards(across) - across * wide * size;
            for (letter, place) in letters {
                let at = if keeps_pixels { [left.round(), top.round()] } else { [left, top] };
                if let Some(picture) = &letter.picture {
                    placed.push((at, picture, *place));
                }
                left += letter.advance * size;
            }
            top += font.line_step() * size;
        }
        let softness = if keeps_pixels { 0.0 } else { 1.0 };
        let fields = |(at, picture, place): &([f32; 2], &LetterPicture, u32),
                      color: [f32; 3],
                      grown: f32| {
            let ([x, y], [left, top], [r, g, b]): (_, _, [f32; 3]) = (*at, picture.corner, color);
            let side = picture.side * size;
            [x + left * size, y + top * size, side, r, g, b, *place as f32, size]
                .into_iter()
                .chain([grown * size, softness, width, height])
        };
        let around = text
            .outline
            .iter()
            .flat_map(|color| placed.iter().flat_map(|letter| fields(letter, *color, OUTLINE)));
        around.chain(placed.iter().flat_map(|letter| fields(letter, text.color, 0.0))).collect()
    }
}

fn create_texture(device: &wgpu::Device) -> wgpu::Texture {
    let side = LETTER_SIDE.saturating_mul(ACROSS);
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("letters"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: LAYERS },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

/// The places go across, then down and then to the next layer, as `vertex` in text.wgsl reads.
fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, place: u32, picture: &LetterPicture) {
    let (row, column) = (place / ACROSS, place % ACROSS);
    let origin = wgpu::Origin3d {
        x: column.saturating_mul(LETTER_SIDE),
        y: (row % ACROSS).saturating_mul(LETTER_SIDE),
        z: row / ACROSS,
    };
    let target = wgpu::TexelCopyTextureInfo { origin, ..texture.as_image_copy() };
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(LETTER_SIDE.saturating_mul(2)),
        rows_per_image: None,
    };
    let size = wgpu::Extent3d { width: LETTER_SIDE, height: LETTER_SIDE, depth_or_array_layers: 1 };
    let distances = picture.distances.iter().flat_map(|it| f16::from_f32(*it).to_le_bytes());
    queue.write_texture(target, &distances.collect::<Vec<_>>(), layout, size);
}
