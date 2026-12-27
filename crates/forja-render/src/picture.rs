use std::collections::BTreeMap;

use forja_assets::Model;

use crate::error::gpu;
use crate::painter::Painter;
use crate::{Frame, Image, RenderError};

/// Largest width or height of a picture, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 4096;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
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
        let painter = pollster::block_on(Painter::new(&instance, None, |_| Ok(COLOR)))?;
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
        let target =
            self.painter.create_texture(COLOR, wgpu::TextureUsages::COPY_SRC, width, height);
        let mut encoder = self.painter.device.create_command_encoder(&Default::default());
        self.painter.draw(&mut encoder, frame, &target, &target.create_view(&Default::default()));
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
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &pixels, layout },
            target.size(),
        );
        self.painter.queue.submit([encoder.finish()]);
        pollster::block_on(scope.pop()).map_or(Ok(()), |error| Err(gpu(error)))?;
        let padded = self.read(&pixels)?;
        let rows = padded.chunks(padded_row_bytes as usize);
        let rgba = rows.flat_map(|row| row.iter().take(row_bytes as usize)).copied().collect();
        Ok(Image { width, height, rgba })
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
