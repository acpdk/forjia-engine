use std::collections::BTreeMap;

use forja_assets::Model;

use crate::error::gpu;
use crate::painter::Painter;
use crate::{Frame, Image, RenderError};

/// Largest width or height of a picture, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 4096;

const BYTES_PER_PIXEL: u32 = 4;

/// Draws pictures without a window.
pub struct Renderer {
    painter: Painter,
    adapter_name: String,
}

impl Renderer {
    /// Opens the best graphics device, or a software one when there is no other.
    ///
    /// # Errors
    /// [`RenderError::NoAdapter`] without a driver, [`RenderError::Gpu`] when it refuses to start.
    pub fn new() -> Result<Self, RenderError> {
        let instance = wgpu::Instance::default();
        let painter = pollster::block_on(Painter::new(&instance, None))?;
        Ok(Self { adapter_name: painter.adapter.get_info().name, painter })
    }

    /// Name of the graphics device, which decides the exact pixels.
    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// Prepares models to be drawn by name, instead of the ones there were.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when they do not fit in the graphics card.
    pub fn load_models(&mut self, models: &BTreeMap<String, Model>) -> Result<(), RenderError> {
        self.painter.load_models(models)
    }

    /// Draws `frame`.
    ///
    /// # Errors
    /// [`RenderError::BadSize`], [`RenderError::TooMuch`] or [`RenderError::Gpu`].
    pub fn render(&self, frame: &Frame, width: u32, height: u32) -> Result<Image, RenderError> {
        let sides = 1..=MAX_IMAGE_SIDE;
        if !sides.contains(&width) || !sides.contains(&height) {
            return Err(RenderError::BadSize(width, height));
        }
        self.painter.check_work(frame)?;
        let scope = self.painter.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let picture = self.painter.create_picture(width, height);
        let mut encoder = self.painter.device.create_command_encoder(&Default::default());
        self.painter.draw(&mut encoder, frame, &picture);
        let rgba = self.finish(encoder, &picture);
        pollster::block_on(scope.pop()).map_or(Ok(()), |error| Err(gpu(error)))?;
        Ok(Image { width, height, rgba: rgba? })
    }

    /// Runs `encoder` and gives the bytes of `picture`, which has 4 per pixel.
    fn finish(
        &self,
        mut encoder: wgpu::CommandEncoder,
        picture: &wgpu::Texture,
    ) -> Result<Vec<u8>, RenderError> {
        let (width, height) = (picture.width(), picture.height());
        let row_bytes = width.saturating_mul(BYTES_PER_PIXEL);
        let padded_row_bytes = row_bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let pixels = self.painter.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pixels"),
            size: u64::from(padded_row_bytes).saturating_mul(u64::from(height)),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(padded_row_bytes),
            rows_per_image: None,
        };
        encoder.copy_texture_to_buffer(
            picture.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &pixels, layout },
            picture.size(),
        );
        self.painter.queue.submit([encoder.finish()]);
        let padded = self.read(&pixels)?;
        let rows = padded.chunks(padded_row_bytes as usize);
        Ok(rows.flat_map(|row| row.iter().take(row_bytes as usize)).copied().collect())
    }

    fn read(&self, buffer: &wgpu::Buffer) -> Result<Vec<u8>, RenderError> {
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            // The receiver only disappears when `read` has already returned an error.
            drop(sender.send(result));
        });
        self.painter.device.poll(wgpu::PollType::wait_indefinitely()).map_err(gpu)?;
        receiver.recv().map_err(gpu)?.map_err(gpu)?;
        Ok(buffer.get_mapped_range(..).map_err(gpu)?.to_vec())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects, clippy::indexing_slicing)]

    use super::*;
    use crate::screen::Screen;
    use forja_schema::{Camera, Projection};
    use wgpu::TextureFormat::{
        Bgra8Unorm, Bgra8UnormSrgb, Rgb10a2Unorm, Rgba8Unorm, Rgba8UnormSrgb, Rgba16Float,
    };

    #[test]
    fn a_window_shows_the_colours_of_the_picture_whatever_its_format() {
        let renderer = Renderer::new().unwrap();
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let item = crate::Item {
            shape: forja_schema::Shape::Ball,
            position: [0.5, 0.25, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [2.0; 3],
            color: [0.8, 0.2, 0.01],
        };
        let background = [0.02, 0.1, 0.5];
        let frame = Frame { background, camera, items: vec![item], models: Vec::new() };
        let device = &renderer.painter.device;
        for format in [Bgra8Unorm, Rgba8Unorm, Bgra8UnormSrgb, Rgba8UnormSrgb] {
            let mut screen = Screen::new(&renderer.painter, format).unwrap();
            for (width, height) in [(65, 33), (40, 70)] {
                let expected = renderer.render(&frame, width, height).unwrap().rgba;
                let middle = ((height / 2 * width + width / 2) * BYTES_PER_PIXEL) as usize;
                assert_ne!(expected[..4], expected[middle..][..4], "the ball is in the middle");

                let window = device.create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                let mut encoder = device.create_command_encoder(&Default::default());
                screen.show(&renderer.painter, &mut encoder, &frame, &window);
                let mut shown = renderer.finish(encoder, &window).unwrap();
                if [Bgra8Unorm, Bgra8UnormSrgb].contains(&format) {
                    shown.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
                }
                // An sRGB window decodes and encodes again, which may round to the next value.
                let tolerance = u8::from([Bgra8UnormSrgb, Rgba8UnormSrgb].contains(&format));
                let near = shown.iter().zip(&expected).all(|(a, b)| a.abs_diff(*b) <= tolerance);
                assert!(near && shown.len() == expected.len(), "{format:?} {width}x{height}");
            }
        }
    }

    #[test]
    fn a_window_gets_a_format_of_8_bits_or_none() {
        let choose = Screen::choose_format;
        assert_eq!(choose(&[Rgba16Float, Rgba8UnormSrgb, Rgba8Unorm]), Some(Rgba8Unorm));
        assert_eq!(choose(&[Rgb10a2Unorm, Bgra8UnormSrgb]), Some(Bgra8UnormSrgb));
        assert_eq!(choose(&[Rgba16Float, Rgb10a2Unorm]), None);
    }
}
