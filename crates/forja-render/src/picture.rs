use std::time::Duration;

use crate::error::gpu;
use forja_schema::TouchMark;
use glam::Vec3;

use crate::marks::Marks;
use crate::mistakes::Watch;
use crate::painter::{COLOR, Painter};
use crate::screen::Enlarger;
use crate::shadows::reach_of;
use crate::stages::Stages;
use crate::turns::{self, Closed, Closing, Turn};
use crate::{Art, Frame, Image, MAX_IMAGE_SIDE, Quality, RenderError};

const BYTES_PER_PIXEL: u32 = 4;

/// Draws pictures without a window.
pub struct Renderer {
    /// Everything below closes in a turn, which the last field ends.
    closing: Closing,
    painter: Painter,
    enlarger: Enlarger,
    marks: Marks,
    adapter_name: String,
    _closed: Closed,
}

impl Renderer {
    /// Opens the best graphics device, or a software one when there is no other.
    ///
    /// # Errors
    /// [`RenderError::NoAdapter`] without a driver, [`RenderError::Gpu`] when it refuses to start.
    pub fn new() -> Result<Self, RenderError> {
        let _turn = Turn::to_open();
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(Painter::find_adapter(&instance, None))?;
        let adapter_info = adapter.get_info();
        let painter = pollster::block_on(Painter::new(adapter, true))?;
        let enlarger = Enlarger::new(&painter.device, COLOR.remove_srgb_suffix())?;
        let marks = Marks::new(&painter.device, COLOR.remove_srgb_suffix());
        let takes_turns = turns::are_needed(&adapter_info);
        Ok(Self {
            closing: Closing(takes_turns),
            painter,
            enlarger,
            marks,
            adapter_name: adapter_info.name,
            _closed: Closed(takes_turns),
        })
    }

    fn turn(&self) -> Turn {
        Turn::take(self.closing.0)
    }

    /// Name of the graphics device, which decides the exact pixels.
    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// Prepares what the next frames name, instead of what there was.
    ///
    /// # Errors
    /// [`RenderError::Gpu`] when they do not fit in the graphics card.
    pub fn load(&mut self, art: &Art) -> Result<(), RenderError> {
        let _turn = self.turn();
        self.painter.load(art)
    }

    /// The same as [`WindowRenderer::resolution`].
    ///
    /// [`WindowRenderer::resolution`]: crate::WindowRenderer::resolution
    pub fn resolution(&self, frame: &Frame) -> Option<f32> {
        self.painter.resolution_that_may_change(frame)
    }

    /// Whether the last picture had work that [`Quality::spread`](crate::Quality::spread) shares out.
    pub fn had_shared_work(&self) -> bool {
        self.painter.has_shared.get()
    }

    /// The same as [`WindowRenderer::limit_resolution`].
    ///
    /// [`WindowRenderer::limit_resolution`]: crate::WindowRenderer::limit_resolution
    pub fn limit_resolution(&mut self, most: f32) {
        self.painter.most_resolution = most;
    }

    /// Draws `frame` after the last one, as a window does: with a steady quality, it has something of
    /// those before. [`Self::render`] always draws one alone.
    ///
    /// # Errors
    /// The same as [`Self::render`].
    pub fn render_next(
        &self,
        frame: &Frame,
        width: u32,
        height: u32,
    ) -> Result<Image, RenderError> {
        self.record(frame, (width, height), false, |encoder, picture| {
            Ok(Image { width, height, rgba: self.finish(encoder, picture)? })
        })
    }

    /// Draws `frame`. The small picture of a pixel art level is enlarged as in a window.
    ///
    /// # Errors
    /// [`RenderError::BadSize`], [`RenderError::TooMuch`] or [`RenderError::Gpu`].
    pub fn render(&self, frame: &Frame, width: u32, height: u32) -> Result<Image, RenderError> {
        self.render_with(frame, &[], width, height)
    }

    /// The same with the touch buttons and sticks over it, as a phone shows them.
    ///
    /// # Errors
    /// The same as [`Self::render`].
    pub fn render_with(
        &self,
        frame: &Frame,
        marks: &[TouchMark],
        width: u32,
        height: u32,
    ) -> Result<Image, RenderError> {
        self.record(frame, (width, height), true, |mut encoder, picture| {
            if !marks.is_empty() {
                let format = Some(COLOR.remove_srgb_suffix());
                let view = wgpu::TextureViewDescriptor { format, ..Default::default() };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("marks"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &picture.create_view(&view),
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                self.marks.draw(&self.painter, &mut pass, marks, picture.size());
            }
            Ok(Image { width, height, rgba: self.finish(encoder, picture)? })
        })
    }

    /// The light of each pixel of `frame` before it is turned into colours, linear, in rows from top to
    /// bottom: without exposure, glow, smooth edges, texts or several samples. The scene is drawn with
    /// every pixel, whatever its `resolution`.
    ///
    /// # Errors
    /// The same as [`Self::render`].
    pub fn light(
        &self,
        frame: &Frame,
        width: u32,
        height: u32,
    ) -> Result<Vec<[f32; 3]>, RenderError> {
        let quality = Quality { resolution: 1.0, steady: false, clean: false, ..frame.quality };
        let frame = Frame { quality, ..frame.clone() };
        self.painter.wanted_light.replace(Some(None));
        let bytes = self.record(&frame, (width, height), true, |encoder, _| {
            match self.painter.wanted_light.take().flatten() {
                Some(light) => self.finish(encoder, &light),
                None => Ok(Vec::new()),
            }
        });
        self.painter.wanted_light.take();
        let number = |bytes: [u8; 2]| half::f16::from_le_bytes(bytes).to_f32();
        let pixel =
            |[r, r2, g, g2, b, b2, _, _]: &[u8; 8]| [[*r, *r2], [*g, *g2], [*b, *b2]].map(number);
        Ok(bytes?.as_chunks::<8>().0.iter().map(pixel).collect())
    }

    /// The nearest and furthest that the shadows of the sun reach in `frame`.
    pub(crate) fn sun_reach(&self, frame: &Frame) -> Option<(f32, f32)> {
        let place = Vec3::from(frame.camera.position);
        let forward = (Vec3::from(frame.camera.target) - place).normalize_or_zero();
        reach_of(&frame.boxes(self.painter.models.boxes(frame)), place, forward)
    }

    /// Draws every shadow and reflection again in the next picture, as if all had changed.
    /// Otherwise those that show the same as in the last one are kept.
    pub fn forget(&self) {
        self.painter.forget();
    }

    /// For each effect of `frame`, how many particles it has alive and the share of a picture of this size
    /// that they cover, from 0 to 1, if nothing hides them. Nothing for an effect that was not loaded.
    pub fn count_particles(
        &self,
        frame: &Frame,
        width: u32,
        height: u32,
    ) -> Vec<Option<(usize, f32)>> {
        self.painter.count_particles(frame, width as f32 / height.max(1) as f32)
    }

    /// Draws `frame` and waits until it is done, without reading it, to measure how long it takes.
    ///
    /// # Errors
    /// The same as [`Self::render`].
    pub fn draw(&self, frame: &Frame, width: u32, height: u32) -> Result<(), RenderError> {
        self.record(frame, (width, height), false, |encoder, _| {
            self.painter.queue.submit([encoder.finish()]);
            let done = wgpu::PollType::wait_indefinitely();
            self.painter.device.poll(done).map(|_| ()).map_err(gpu)
        })
    }

    /// The same, and says how long the graphics card took with each part of the picture, in the order in
    /// which it drew them. Nothing if the card cannot say it.
    ///
    /// # Errors
    /// The same as [`Self::render`].
    pub fn draw_in_stages(
        &self,
        frame: &Frame,
        width: u32,
        height: u32,
    ) -> Result<Option<Vec<(&'static str, Duration)>>, RenderError> {
        self.painter.stages.replace(Stages::new(&self.painter.device));
        let times = self.record(frame, (width, height), false, |mut encoder, _| {
            let Painter { device, queue, stages, .. } = &self.painter;
            let Some(stages) = stages.take() else {
                queue.submit([encoder.finish()]);
                return crate::mistakes::wait_for(device, None).map(|()| None);
            };
            let marks = stages.resolve(device, &mut encoder);
            queue.submit([encoder.finish()]);
            Ok(Some(stages.times(&self.read(&marks)?, queue.get_timestamp_period())))
        });
        self.painter.stages.take();
        times
    }

    /// Writes down how to draw `frame`, and `finish` does it. With `is_alone` the picture has nothing of
    /// those before.
    fn record<T>(
        &self,
        frame: &Frame,
        (width, height): (u32, u32),
        is_alone: bool,
        finish: impl FnOnce(wgpu::CommandEncoder, &wgpu::Texture) -> Result<T, RenderError>,
    ) -> Result<T, RenderError> {
        let sides = 1..=MAX_IMAGE_SIDE;
        if !sides.contains(&width) || !sides.contains(&height) {
            return Err(RenderError::BadSize(width, height));
        }
        self.painter.check_work(frame, (width, height))?;
        let _turn = self.turn();
        let watch = Watch::start(&self.painter.device, wgpu::ErrorFilter::Validation);
        let mut encoder = self.painter.device.create_command_encoder(&Default::default());
        let (small_width, small_height) = self.painter.picture_size((width, height));
        let mut picture = self.painter.create_picture(small_width, small_height);
        self.painter.draw(&mut encoder, frame, &picture, is_alone);
        if (small_width, small_height) != (width, height) {
            let large = self.painter.create_picture(width, height);
            drop(self.enlarger.copy(&self.painter.device, &mut encoder, &picture, &large));
            picture = large;
        }
        let result = finish(encoder, &picture);
        self.painter.end(watch, result)
    }

    /// Runs `encoder` and gives the bytes of `picture`.
    fn finish(
        &self,
        mut encoder: wgpu::CommandEncoder,
        picture: &wgpu::Texture,
    ) -> Result<Vec<u8>, RenderError> {
        let (width, height) = (picture.width(), picture.height());
        let pixel_bytes = picture.format().block_copy_size(None).unwrap_or(BYTES_PER_PIXEL);
        let row_bytes = width.saturating_mul(pixel_bytes);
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
    use crate::letters_for_tests as letters;
    use crate::screen::Screen;
    use forja_schema::{Camera, Look, Pixels, Projection, TouchLabel};
    use wgpu::TextureFormat::{
        Bgra8Unorm, Bgra8UnormSrgb, Rgb10a2Unorm, Rgba8Unorm, Rgba8UnormSrgb, Rgba16Float,
    };

    fn window_texture(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    #[test]
    fn a_window_shows_the_colours_of_the_picture_whatever_its_format() {
        let mut renderer = Renderer::new().unwrap();
        let _turn = renderer.turn();
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let item = crate::Item {
            id: 0,
            shape: forja_schema::Shape::Ball,
            position: [0.5, 0.25, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [2.0; 3],
            color: [0.8, 0.2, 0.01],
        };
        let background = [0.02, 0.1, 0.5];
        let frame = Frame { items: vec![item], ..Frame::new(camera, background) };
        let pixels = Pixels { width: 16, height: 16, palette: Vec::new() };
        let formats = [Bgra8Unorm, Rgba8Unorm, Bgra8UnormSrgb, Rgba8UnormSrgb];
        let levels = [None, Some(pixels)].into_iter();
        for (pixels, format) in levels.flat_map(|it| formats.map(|format| (it.clone(), format))) {
            renderer.load(&Art { pixels, ..Art::default() }).unwrap();
            let device = &renderer.painter.device;
            let mut screen = Screen::new(&renderer.painter, format).unwrap();
            for (width, height) in [(65, 33), (40, 70)] {
                let expected = renderer.render(&frame, width, height).unwrap().rgba;
                let middle = ((height / 2 * width + width / 2) * BYTES_PER_PIXEL) as usize;
                assert_ne!(expected[..4], expected[middle..][..4], "the ball is in the middle");

                let window = window_texture(device, format, width, height);
                let mut encoder = device.create_command_encoder(&Default::default());
                screen.draw(&renderer.painter, &mut encoder, (&frame, false), (width, height));
                screen.copy(&renderer.painter, &mut encoder, &[], &window);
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
    fn a_limit_draws_less_than_the_scene_asks_for_and_never_more() {
        let mut renderer = Renderer::new().unwrap();
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let item = crate::Item {
            id: 0,
            shape: forja_schema::Shape::Ball,
            position: [0.5, 0.25, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [2.0; 3],
            color: [0.8, 0.2, 0.01],
        };
        let mut draw = |resolution: Option<f32>, most: f32, pixels: Option<Pixels>| {
            let look = resolution.map(|_| Look::default());
            let resolution = resolution.unwrap_or(1.0);
            let quality = Quality { resolution, ..Quality::default() };
            let plain = Frame::new(camera.clone(), [0.02, 0.1, 0.5]);
            let frame = Frame { items: vec![item], look, quality, ..plain };
            renderer.load(&Art { pixels, ..Art::default() }).unwrap();
            renderer.painter.most_resolution = most;
            renderer.render(&frame, 64, 64).unwrap().rgba
        };
        assert_eq!(draw(Some(1.0), 0.5, None), draw(Some(0.5), 1.0, None));
        assert_eq!(draw(Some(0.5), 0.8, None), draw(Some(0.5), 1.0, None));
        // Without a look, colours stay as they are written but at the edges.
        let (small, whole) = (draw(None, 0.5, None), draw(None, 1.0, None));
        assert_ne!(small, whole);
        let is_near = |(a, b): &(&u8, &u8)| a.abs_diff(**b) <= 2;
        let near = small.iter().zip(&whole).filter(is_near).count();
        assert!(near * 10 > whole.len() * 9, "{near} of {}", whole.len());
        let pixels = Some(Pixels { width: 32, height: 32, palette: Vec::new() });
        assert_eq!(draw(None, 0.5, pixels.clone()), draw(None, 1.0, pixels));
    }

    #[test]
    fn a_window_gets_a_format_of_8_bits_or_none() {
        let choose = Screen::choose_format;
        assert_eq!(choose(&[Rgba16Float, Rgba8UnormSrgb, Rgba8Unorm]), Some(Rgba8Unorm));
        assert_eq!(choose(&[Rgb10a2Unorm, Bgra8UnormSrgb]), Some(Bgra8UnormSrgb));
        assert_eq!(choose(&[Rgba16Float, Rgb10a2Unorm]), None);
    }

    #[test]
    fn touch_marks_are_drawn_over_the_picture_in_their_place() {
        let renderer = Renderer::new().unwrap();
        let _turn = renderer.turn();
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let (width, height) = (400, 300);
        let button = TouchMark {
            centre: [300.0, 100.0],
            radius: 60.0,
            knob: None,
            is_held: false,
            label: None,
        };
        let stick = TouchMark { centre: [100.0, 100.0], knob: Some([0.0, 1.0]), ..button.clone() };
        let held = TouchMark { is_held: true, ..button.clone() };
        let device = &renderer.painter.device;
        let show = |background: f32, marks: &[TouchMark]| {
            let mut screen = Screen::new(&renderer.painter, Rgba8Unorm).unwrap();
            let window = window_texture(device, Rgba8Unorm, width, height);
            let mut encoder = device.create_command_encoder(&Default::default());
            let frame = Frame::new(camera.clone(), [background; 3]);
            screen.draw(&renderer.painter, &mut encoder, (&frame, false), (width, height));
            screen.copy(&renderer.painter, &mut encoder, marks, &window);
            renderer.finish(encoder, &window).unwrap()
        };
        let at = |rgba: &[u8], x: u32, y: u32| rgba[((y * width + x) * BYTES_PER_PIXEL) as usize];
        for background in [0.0, 1.0] {
            let plain = at(&show(background, &[]), 0, 0);
            let shown = show(background, &[stick.clone(), button.clone()]);
            assert_eq!(at(&shown, 200, 20), plain, "outside");
            let line = [241, 242, 243, 244].map(|x| at(&shown, x, 100).abs_diff(plain));
            let edge = [237, 238, 239].map(|x| at(&shown, x, 100).abs_diff(plain));
            assert!(line.into_iter().chain(edge).any(|it| it > 80), "{line:?} {edge:?}");
        }
        let shown = show(0.0, &[stick, button]);
        let knob = at(&shown, 100, 170);
        assert!(knob > at(&shown, 100, 80) + 80, "the knob is at the lower end");
        assert!(at(&show(0.0, &[held]), 300, 100) > at(&shown, 300, 100) + 40, "held is brighter");
    }

    #[test]
    fn touch_marks_say_what_they_do_in_a_window_and_in_a_picture() {
        let font = forja_assets::Font::read(letters::letters()).unwrap();
        let mut renderer = Renderer::new().unwrap();
        let _turn = renderer.turn();
        let fonts = [("font".to_string(), font)].into();
        renderer.load(&Art { fonts, ..Art::default() }).unwrap();
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let frame = Frame::new(camera, [0.0; 3]);
        let label = Some(TouchLabel { text: "o".to_string(), font: "font".to_string() });
        let button = TouchMark {
            centre: [300.0, 100.0],
            radius: 60.0,
            knob: None,
            is_held: false,
            label: label.clone(),
        };
        let stick = TouchMark { centre: [100.0, 100.0], knob: Some([0.0, 1.0]), ..button.clone() };
        let silent = |mark: &TouchMark| TouchMark { label: None, ..mark.clone() };
        let (width, height) = (400, 300);
        let draw =
            |marks: &[TouchMark]| renderer.render_with(&frame, marks, width, height).unwrap();
        let with = draw(&[stick.clone(), button.clone()]);
        let without = draw(&[silent(&stick), silent(&button)]);
        // The letters are within the button and within the knob, which is 24 wide at the lower end.
        let changed = (0..width * height).filter(|index| {
            let start = (index * BYTES_PER_PIXEL) as usize;
            with.rgba[start..start + 4] != without.rgba[start..start + 4]
        });
        let mut found = [0, 0];
        for (x, y) in changed.map(|it| ((it % width) as f32, (it / width) as f32)) {
            let in_button = glam::vec2(x - 300.0, y - 100.0).length() < 60.0;
            assert!(in_button || glam::vec2(x - 100.0, y - 160.0).length() < 24.0, "{x} {y}");
            found[usize::from(in_button)] += 1;
        }
        assert!(found[0] > 100 && found[1] > 600, "{found:?}");

        let device = &renderer.painter.device;
        let mut screen = Screen::new(&renderer.painter, Rgba8Unorm).unwrap();
        let window = window_texture(device, Rgba8Unorm, width, height);
        let mut encoder = device.create_command_encoder(&Default::default());
        screen.draw(&renderer.painter, &mut encoder, (&frame, false), (width, height));
        screen.copy(&renderer.painter, &mut encoder, &[stick, button], &window);
        assert!(renderer.finish(encoder, &window).unwrap() == with.rgba);
    }

    #[test]
    fn models_lose_only_the_detail_that_does_not_fit_and_not_when_the_camera_turns() {
        let mut renderer = Renderer::new().unwrap();
        let _turn = renderer.turn();
        let models = [("ball".to_string(), crate::ball_for_tests::ball(64))].into();
        renderer.load(&Art { models, ..Art::default() }).unwrap();
        let item = |x: u8| crate::Item {
            id: 0,
            shape: forja_schema::Shape::Box,
            position: [f32::from(x), 0.0, -4.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [1.0; 3],
            color: [1.0; 3],
        };
        let models = (0..20).map(|x| crate::PlacedModel {
            model: "ball".to_string(),
            item: item(x),
            animation: None,
            expression: Default::default(),
            coat: None,
        });
        let models: Vec<_> = models.collect();
        let with = |fine_models: bool, most: u64, target: [f32; 3]| {
            let projection = Projection::Perspective { fov_degrees: 60.0 };
            let camera = Camera { position: [0.0; 3], target, projection };
            let matrix = crate::frame::view_projection(&camera, 1.0);
            let quality = crate::Quality { fine_models, ..Default::default() };
            let frame = Frame { models: models.clone(), quality, ..Frame::new(camera, [0.0; 3]) };
            renderer.painter.models.mistake_within(
                most,
                &frame,
                &crate::sight::Sight::new(matrix, 1_000),
            )
        };
        let mistake = |most, target| with(false, most, target);
        let ahead = [0.0, 0.0, -1.0];
        let whole = models.len() as u64 * 64 * 64 * 2;
        assert_eq!(mistake(whole, ahead).unwrap(), 0.5);
        assert_eq!(with(true, whole, ahead).unwrap(), 0.125, "finer when asked");
        let (some, few) = (mistake(whole / 6, ahead).unwrap(), mistake(whole / 15, ahead).unwrap());
        assert!(0.5 < some && some < few, "{some} {few}");
        assert_eq!(mistake(whole / 15, [1.0, 0.0, -1.0]).unwrap(), few);
        assert!(matches!(mistake(20, ahead), Err(RenderError::TooMuch)));
    }

    #[test]
    fn a_lamp_counts_only_the_models_that_each_of_its_maps_sees() {
        let mut renderer = Renderer::new().unwrap();
        let _turn = renderer.turn();
        let models = [("ball".to_string(), crate::ball_for_tests::ball(64))].into();
        renderer.load(&Art { models, ..Art::default() }).unwrap();
        let item = |x: f32, side: f32| crate::Item {
            id: 0,
            shape: forja_schema::Shape::Box,
            position: [x, 0.0, -4.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [side; 3],
            color: [1.0; 3],
        };
        let model = crate::PlacedModel {
            model: "ball".to_string(),
            item: item(0.0, 2.0),
            animation: None,
            expression: Default::default(),
            coat: None,
        };
        let lamp = forja_schema::Lamp {
            color: [1.0; 3],
            reach: 9.0,
            shadows: true,
            flat_shadows: false,
            softness: 0.0,
        };
        // So near that it needs all its triangles, but only one of the six maps sees it.
        let lamp = crate::PlacedLamp { lamp, item: item(1.6, 0.01) };
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0; 3], target: [0.0, 0.0, -4.0], projection };
        let matrix = crate::frame::view_projection(&camera, 1.0);
        let sight = crate::sight::Sight::new(matrix, 1_000);
        let frame =
            Frame { models: vec![model], lamps: vec![lamp], ..Frame::new(camera, [0.0; 3]) };
        let mistake = |most| renderer.painter.models.mistake_within(most, &frame, &sight).unwrap();
        // Once for the camera and once for the lamp.
        let whole = 64 * 64 * 2;
        assert_eq!(mistake(2 * whole), 0.5);
        assert!(mistake(whole) > 0.5);
    }

    /// The clusters that the last picture drew first, and those that it missed at first.
    fn clusters_drawn(renderer: &Renderer) -> [u32; 2] {
        let draws = renderer.painter.cull.get().unwrap().last_draws.borrow().clone().unwrap();
        let device = &renderer.painter.device;
        let copy = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: draws.size(),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&draws, 0, &copy, 0, None);
        renderer.painter.queue.submit([encoder.finish()]);
        let bytes = renderer.read(&copy).unwrap();
        let numbers: Vec<_> =
            bytes.as_chunks::<4>().0.iter().map(|it| u32::from_le_bytes(*it)).collect();
        [1, 5].map(|at| numbers.chunks(8).map(|draws| draws[at]).sum())
    }

    #[test]
    fn what_something_hides_is_not_drawn_and_what_appears_is() {
        check_what_is_drawn(None);
        let coat = forja_schema::Coat { name: "own".to_string(), numbers: Default::default() };
        check_what_is_drawn(Some(coat));
    }

    /// With a ball that has that material of the game.
    fn check_what_is_drawn(coat: Option<forja_schema::Coat>) {
        let material = crate::MaterialArt {
            source: "fn corner(at: At) -> vec3f { return at.own * 1.05; }
                fn surface(at: At, plain: Surface) -> Surface { return plain; }"
                .to_string(),
            numbers: Default::default(),
            images: Default::default(),
            corners: Some(forja_schema::MaterialCorners {
                cells: 1,
                reach: 0.1,
                near_camera: false,
            }),
            sees_behind: false,
            reads_grid: false,
            fills: false,
        };
        let mut renderer = Renderer::new().unwrap();
        let _turn = renderer.turn();
        let models = [("ball".to_string(), crate::ball_for_tests::ball(64))].into();
        let materials = [("own".to_string(), material)].into();
        renderer.load(&Art { models, materials, ..Art::default() }).unwrap();
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let item = |position, side| crate::Item {
            id: 0,
            shape: forja_schema::Shape::Box,
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [side; 3],
            color: [0.5; 3],
        };
        let ball = crate::PlacedModel {
            model: "ball".to_string(),
            coat,
            animation: None,
            expression: Default::default(),
            item: item([0.0; 3], 2.0),
        };
        let frame = |has_wall: bool, contact_shade, skip_hidden| {
            let look = forja_schema::Look { contact_shade, ..Default::default() };
            let quality = Quality { skip_hidden, ..Quality::default() };
            let items = if has_wall { vec![item([0.0, 0.0, 2.5], 3.0)] } else { Vec::new() };
            let models = vec![ball.clone()];
            Frame {
                items,
                models,
                look: Some(look),
                quality,
                ..Frame::new(camera.clone(), [0.0; 3])
            }
        };
        let next = |has_wall, contact_shade| {
            let draw = |skip_hidden| {
                let frame = frame(has_wall, contact_shade, skip_hidden);
                renderer.render_next(&frame, 640, 480).unwrap()
            };
            assert!(draw(true) == draw(false), "{has_wall} {contact_shade}");
            clusters_drawn(&renderer)
        };
        // Nobody knows yet what is hidden.
        let [all, missed] = next(true, false);
        assert!(all > 8 && missed == 0, "{all} {missed}");
        assert_eq!(next(true, false), [0, 0]);
        // The wall goes away.
        let [first, appeared] = next(false, false);
        assert_eq!([first, appeared], [0, all]);
        let [first, appeared] = next(false, false);
        assert!(first > all / 3 && appeared == 0, "{first} {appeared} {all}");
        // The depth of the contact shade is enough to know it in the same picture.
        assert_eq!(next(true, true), [0, 0]);
    }

    #[test]
    fn the_card_says_how_long_each_part_of_a_picture_takes() {
        let renderer = Renderer::new().unwrap();
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0, 1.0, 5.0], target: [0.0; 3], projection };
        let mut frame = Frame::new(camera, [0.5; 3]);
        frame.look = Some(Look { contact_shade: true, mirrors: true, ..Look::default() });
        let before = renderer.render(&frame, 64, 64).unwrap();
        let times = renderer.draw_in_stages(&frame, 64, 64).unwrap();
        let can_say = renderer.painter.device.features().contains(crate::stages::FEATURES);
        assert_eq!(times.is_some(), can_say);
        let parts = times.map(|times| times.into_iter().map(|(part, _)| part).collect::<Vec<_>>());
        let expected = [
            "contact shade",
            "things",
            "mirrors",
            "smoke, particles and labels",
            "finish",
            "texts",
        ];
        assert!(parts.is_none_or(|parts| parts == expected));
        assert!(renderer.painter.stages.borrow().is_none(), "the next one is not measured");
        assert!(renderer.render(&frame, 64, 64).unwrap() == before);
    }

    #[test]
    fn effects_are_prepared_when_a_scene_asks_for_them_or_says_that_it_will() {
        let projection = Projection::Orthographic { height: 4.0 };
        let camera = Camera { position: [0.0, 0.0, 5.0], target: [0.0; 3], projection };
        let plain = Frame::new(camera, [0.5; 3]);
        let look = forja_schema::Look { contact_shade: true, mirrors: true, ..Default::default() };
        let asks = Frame { look: Some(look.clone()), ..plain.clone() };
        let draw = |looks: Vec<forja_schema::Look>, frame: &Frame| {
            let mut renderer = Renderer::new().unwrap();
            let _turn = renderer.turn();
            renderer.load(&Art { looks, ..Art::default() }).unwrap();
            let image = renderer.render(frame, 64, 64).unwrap();
            let painter = &renderer.painter;
            (image, [painter.contact.get().is_some(), painter.mirrors.get().is_some()])
        };
        let (image, are_ready) = draw(Vec::new(), &plain);
        assert_eq!(are_ready, [false, false]);
        assert_eq!(draw(Vec::new(), &asks).1, [true, true]);
        let (same, are_ready) = draw(vec![look], &plain);
        assert_eq!(are_ready, [true, true]);
        assert!(image == same, "nobody sees how they are prepared");
    }

    /// A level with something of each kind, one at a time.
    fn levels_with_one_thing() -> (Art, Frame, Vec<(&'static str, Frame)>) {
        use crate::*;
        let material = MaterialArt {
            source: "fn surface(at: At, plain: Surface) -> Surface { return plain; }".to_string(),
            numbers: Default::default(),
            images: Default::default(),
            corners: None,
            sees_behind: false,
            reads_grid: false,
            fills: false,
        };
        let art = Art {
            models: [("ball".to_string(), crate::ball_for_tests::ball(16))].into(),
            materials: [("own".to_string(), material)].into(),
            fonts: [(
                "plain".to_string(),
                forja_assets::Font::read(crate::letters_for_tests::letters()).unwrap(),
            )]
            .into(),
            ..Art::default()
        };
        let projection = Projection::Perspective { fov_degrees: 60.0 };
        let camera = Camera { position: [0.0, 1.0, 5.0], target: [0.0; 3], projection };
        let item = |height| Item {
            id: 1,
            shape: forja_schema::Shape::Box,
            position: [0.0, height, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [1.0; 3],
            color: [0.5; 3],
        };
        let mut plain = Frame::new(camera, [0.5; 3]);
        plain.items.push(item(-1.0));
        let hair: forja_schema::Hair = serde_json::from_str(r#"{"length": 0.3}"#).unwrap();
        let locks = hair.roots();
        let locks = locks.iter().flat_map(|[x, y, z]| [[*x, *y, *z], [*x, y - 0.3, *z]]).collect();
        let lamp = |shadows, flat_shadows| {
            let lamp = forja_schema::Lamp { shadows, flat_shadows, ..Default::default() };
            PlacedLamp { lamp, item: item(2.0) }
        };
        let cloth = |coat| PlacedCloth {
            cloth: Default::default(),
            coat,
            item: item(0.0),
            points: vec![[0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0]],
            row: 2,
            on: None,
        };
        let coat = || forja_schema::Coat { name: "own".to_string(), numbers: Default::default() };
        let model = PlacedModel {
            model: "ball".to_string(),
            item: item(0.0),
            animation: None,
            expression: Default::default(),
            coat: None,
        };
        let label = forja_schema::Label {
            text: "A".to_string(),
            font: "plain".to_string(),
            place: Default::default(),
            size: 0.5,
            color: [1.0; 3],
            outline: None,
        };
        let smoke = PlacedSmoke {
            corner: [-1.0; 3],
            side: 0.5,
            size: [4; 3],
            amounts: vec![200; 64],
            strength: 1.0,
            visibility: 1.0,
            color: [0.5; 3],
        };
        let with = |change: &dyn Fn(&mut Frame)| {
            let mut frame = plain.clone();
            change(&mut frame);
            frame
        };
        let levels = vec![
            ("a model", with(&|it| it.models.push(model.clone()))),
            (
                "a material",
                with(&|it| {
                    it.coats.push(PlacedCoat { coat: coat(), item: item(0.0), grid: None });
                }),
            ),
            (
                "water",
                with(&|it| {
                    let water = serde_json::from_str("{}").unwrap();
                    it.waters.push(PlacedWater { water, item: item(0.0) });
                }),
            ),
            ("smoke", with(&|it| it.smokes.push(smoke.clone()))),
            ("cloth", with(&|it| it.cloths.push(cloth(None)))),
            (
                "hair",
                with(&|it| {
                    let (hair, points) = (hair.clone(), Vec::clone(&locks));
                    it.hairs.push(PlacedHair { hair, item: item(0.0), points, row: 2, on: None });
                }),
            ),
            (
                "a label",
                with(&|it| {
                    it.labels.push(PlacedLabel { label: label.clone(), item: item(0.0), layer: 0 });
                }),
            ),
            ("a room", with(&|it| it.rooms.push(Item { size: [9.0; 3], ..item(0.0) }))),
            ("a lamp", with(&|it| it.lamps.push(lamp(false, false)))),
            ("a lamp with shadows", with(&|it| it.lamps.push(lamp(true, false)))),
            ("a lamp with flat shadows", with(&|it| it.lamps.push(lamp(false, true)))),
            ("shadows of the sun", with(&|it| it.sun.shadows = true)),
            (
                "fog",
                with(&|it| {
                    it.fog =
                        Some(serde_json::from_str(r#"{"visibility": 20, "lit": true}"#).unwrap())
                }),
            ),
        ];
        (art, plain, levels)
    }

    #[test]
    fn what_a_level_may_show_makes_nothing_when_it_comes() {
        use forja_schema::SlowThing::{
            Cloth, FlatShadows, Fog, Hair, Labels, LampShadows, Lamps, Pools, Rooms, Smoke,
            SunShadows, Water,
        };
        let all = [
            Cloth,
            FlatShadows,
            Fog,
            Hair,
            Labels,
            LampShadows,
            Lamps,
            Pools,
            Rooms,
            Smoke,
            SunShadows,
            Water,
        ];
        let (art, plain, levels) = levels_with_one_thing();
        let play = |look: &Option<forja_schema::Look>, may_show| {
            let with_look = |frame: &Frame| {
                let frame = Frame { look: look.clone(), ..frame.clone() };
                Frame { quality: Quality::of(&frame), ..frame }
            };
            let mut renderer = Renderer::new().unwrap();
            let _turn = renderer.turn();
            let looks = look.iter().cloned().collect();
            renderer.load(&Art { may_show, looks, ..art.clone() }).unwrap();
            let image = renderer.render_next(&with_look(&plain), 80, 80).unwrap();
            let count = || {
                let made = renderer.painter.device.get_internal_counters().hal;
                made.render_pipelines.read().saturating_add(made.compute_pipelines.read())
            };
            let mut late = Vec::new();
            for (name, level) in &levels {
                let (before, level) = (count(), with_look(level));
                // Only the second one knows what moved.
                renderer.render_next(&level, 80, 80).unwrap();
                renderer.render_next(&level, 80, 80).unwrap();
                late.extend((count() > before).then_some(*name));
            }
            (image, late)
        };
        for look in [None, Some(forja_schema::Look::default())] {
            let (image, late) = play(&look, None);
            assert!(late.len() > 6, "{late:?}");
            let (same, late) = play(&look, Some(all.into()));
            assert_eq!(late, Vec::<&str>::new(), "{look:?}");
            assert!(image == same, "nobody sees how they are prepared");
        }
    }
}
