use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use forja_assets::{Font, LETTER_SIDE, Letter, LetterPicture};
use half::f16;

use crate::Frame;
use crate::error::RenderError;

/// Most letters of a picture, counting spaces.
pub(crate) const MAX_PICTURE_LETTERS: usize = 16_384;
/// Letters across and down in a layer of the texture.
const ACROSS: u32 = 8;
const LAYERS: u32 = 8;
/// Most different letters of a picture.
pub(crate) const MAX_DIFFERENT: u32 = ACROSS * ACROSS * LAYERS;
/// Width of the line around a letter, in heights of a line. The pictures of letters reach further.
pub(crate) const OUTLINE: f32 = 0.05;

/// The fonts, and the pictures of the letters that were already drawn.
#[derive(Default)]
pub(crate) struct Letters {
    fonts: BTreeMap<String, Font>,
    kept: RefCell<Kept>,
}

/// Where each letter is in the texture.
#[derive(Default)]
struct Kept {
    texture: Option<wgpu::Texture>,
    letters: BTreeMap<(String, char), (Letter, u32)>,
    /// How many places of the texture are taken.
    taken: u32,
}

/// The square of a letter of a text, in heights of a line.
pub(crate) struct Square {
    /// Where its letter starts, from the place of the text, to the right and down.
    pub(crate) start: [f32; 2],
    /// Its upper left corner, from there.
    pub(crate) corner: [f32; 2],
    pub(crate) side: f32,
    /// Its place in the texture.
    pub(crate) place: f32,
}

impl Letters {
    pub(crate) fn load(&mut self, fonts: &BTreeMap<String, Font>) {
        self.fonts.clone_from(fonts);
        self.kept.take();
    }

    /// Refuses a picture that would take too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        let letters = texts_of(frame).flat_map(|(_, text)| text.chars());
        let count = letters.take(MAX_PICTURE_LETTERS.saturating_add(1)).count();
        if count > MAX_PICTURE_LETTERS {
            return Err(RenderError::TooManyLetters);
        }
        let letters = texts_of(frame).flat_map(|(font, text)| {
            let font = self.font_of(font).map(|(name, _)| name);
            text.chars().map(move |letter| (font, letter))
        });
        let different = letters.collect::<BTreeSet<_>>().len();
        if different > MAX_DIFFERENT as usize { Err(RenderError::TooManyLetters) } else { Ok(()) }
    }

    /// Puts in the texture every letter of a picture, which has to be there at the same time.
    pub(crate) fn prepare(&self, device: &wgpu::Device, queue: &wgpu::Queue, frame: &Frame) {
        self.keep(device, queue, &texts_of(frame).collect::<Vec<_>>());
    }

    /// Puts in the texture the letters of some fonts, given before each text.
    pub(crate) fn keep(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texts: &[(&String, &String)],
    ) {
        let mut kept = self.kept.borrow_mut();
        if !self.fill(device, queue, &mut kept, texts) {
            *kept = Kept::default();
            self.fill(device, queue, &mut kept, texts);
        }
    }

    /// The pictures of the letters. Nothing before the first one.
    pub(crate) fn view(&self) -> Option<wgpu::TextureView> {
        Some(self.kept.borrow().texture.as_ref()?.create_view(&Default::default()))
    }

    /// The font with a name, or the first one when it is unknown, to make the mistake visible.
    fn font_of(&self, name: &str) -> Option<(&String, &Font)> {
        self.fonts.get_key_value(name).or_else(|| self.fonts.first_key_value())
    }

    /// False when there is no room for them.
    fn fill(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        kept: &mut Kept,
        texts: &[(&String, &String)],
    ) -> bool {
        for (font, text) in texts {
            let Some((name, font)) = self.font_of(font) else { continue };
            for letter in text.chars().filter(|letter| *letter != '\n') {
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

    /// The letters of a text whose place is at these shares of its width and height, to the right
    /// and down. Each line is aligned to it too.
    pub(crate) fn lay(&self, font: &str, text: &str, [across, down]: [f32; 2]) -> Vec<Square> {
        let Some((name, font)) = self.font_of(font) else { return Vec::new() };
        let kept = self.kept.borrow();
        let lines: Vec<&str> = text.split('\n').collect();
        let tall = 1.0 + font.line_step() * (lines.len() as f32 - 1.0);
        let mut top = -down * tall;
        let mut squares = Vec::new();
        for line in lines {
            let letters: Vec<_> = line
                .chars()
                .filter_map(|letter| kept.letters.get(&(name.clone(), letter)))
                .collect();
            let wide: f32 = letters.iter().map(|(letter, _)| letter.advance).sum();
            let mut left = -across * wide;
            for (letter, place) in letters {
                if let Some(LetterPicture { corner, side, .. }) = &letter.picture {
                    squares.push(Square {
                        start: [left, top],
                        corner: *corner,
                        side: *side,
                        place: *place as f32,
                    });
                }
                left += letter.advance;
            }
            top += font.line_step();
        }
        squares
    }
}

/// The font and the letters of everything that a picture says.
fn texts_of(frame: &Frame) -> impl Iterator<Item = (&String, &String)> {
    let texts = frame.texts.iter().map(|it| (&it.font, &it.text));
    let menu = frame.menu.iter().flat_map(|menu| &menu.texts).map(|it| (&it.font, &it.text));
    texts.chain(menu).chain(frame.labels.iter().map(|it| (&it.label.font, &it.label.text)))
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
