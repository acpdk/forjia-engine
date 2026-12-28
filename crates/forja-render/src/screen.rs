use forja_schema::TouchMark;
use wgpu::TextureFormat;
use wgpu::util::DeviceExt;

use crate::marks::Marks;
use crate::mistakes::Watch;
use crate::painter::{COLOR, Painter};
use crate::{Frame, RenderError};

/// Formats a window may have. They hold 8 bits per colour, as a finished picture does. The second ones
/// encode the colours again, so they are only used without the first.
const FORMATS: [[TextureFormat; 2]; 2] = [
    [TextureFormat::Bgra8Unorm, TextureFormat::Rgba8Unorm],
    [TextureFormat::Bgra8UnormSrgb, TextureFormat::Rgba8UnormSrgb],
];

/// Copies a finished picture to a window, or to a larger picture, without changing its colours. Each
/// pixel becomes a square of whole pixels, as large as fits, with black around them all.
pub(crate) struct Enlarger {
    pipeline: wgpu::RenderPipeline,
    target_format: TextureFormat,
    /// How the shader reads a picture. A target that is not sRGB gets its bytes as they are; one
    /// that is encodes what it gets, so the shader reads the picture decoded.
    picture_format: TextureFormat,
}

/// Draws pictures in a window.
pub(crate) struct Screen {
    enlarger: Enlarger,
    marks: Marks,
    /// The last picture. The next one uses it again if it has the same size.
    picture: wgpu::Texture,
}

impl Enlarger {
    pub(crate) fn new(
        device: &wgpu::Device,
        target_format: TextureFormat,
    ) -> Result<Self, RenderError> {
        let watch = Watch::start(device, wgpu::ErrorFilter::Validation);
        let shader = device.create_shader_module(wgpu::include_wgsl!("screen.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("screen"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(target_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let picture_format = if target_format == target_format.remove_srgb_suffix() {
            COLOR.remove_srgb_suffix()
        } else {
            COLOR
        };
        let enlarger = Self { pipeline, target_format, picture_format };
        watch.end().map(|()| enlarger)
    }

    /// Returns the pass, for what goes over the picture.
    pub(crate) fn copy<'pass>(
        &self,
        device: &wgpu::Device,
        encoder: &'pass mut wgpu::CommandEncoder,
        picture: &wgpu::Texture,
        target: &wgpu::Texture,
    ) -> wgpu::RenderPass<'pass> {
        let view = |texture: &wgpu::Texture, format| {
            let format = Some(format);
            texture.create_view(&wgpu::TextureViewDescriptor { format, ..Default::default() })
        };
        let place = place_of(picture.size(), target.size());
        let place = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("screen"),
            contents: &place.map(i32::to_le_bytes).concat(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let picture = view(picture, self.picture_format);
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&picture),
                },
                wgpu::BindGroupEntry { binding: 1, resource: place.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view(target, self.target_format),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
        pass
    }
}

/// The shader's `Place`: where the picture starts and how much larger it is, then nothing.
fn place_of(picture: wgpu::Extent3d, target: wgpu::Extent3d) -> [i32; 4] {
    let fits = |target: u32, picture| target.checked_div(picture).unwrap_or_default();
    let scale = fits(target.width, picture.width).min(fits(target.height, picture.height)).max(1);
    let start = |target: u32, picture: u32| {
        let left = i64::from(target).saturating_sub(picture.saturating_mul(scale).into());
        i32::try_from(left.div_euclid(2)).unwrap_or_default()
    };
    let scale = i32::try_from(scale).unwrap_or(i32::MAX);
    [start(target.width, picture.width), start(target.height, picture.height), scale, 0]
}

/// Where a window shows the small picture of a pixel art level: the pixel in which it starts, which
/// may be outside, and how many pixels of the window each of its own takes.
pub fn place_in_window(picture: (u32, u32), window: (u32, u32)) -> ([i32; 2], i32) {
    let size = |(width, height)| wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let [left, top, scale, _] = place_of(size(picture), size(window));
    ([left, top], scale)
}

impl Screen {
    /// The format to use in a window that offers `offered`, with those that cost it less first.
    pub(crate) fn choose_format(offered: &[TextureFormat]) -> Option<TextureFormat> {
        let find = |good: [TextureFormat; 2]| offered.iter().find(|it| good.contains(it));
        FORMATS.into_iter().find_map(find).copied()
    }

    pub(crate) fn new(
        painter: &Painter,
        window_format: TextureFormat,
    ) -> Result<Self, RenderError> {
        let enlarger = Enlarger::new(&painter.device, window_format)?;
        let watch = Watch::start(&painter.device, wgpu::ErrorFilter::Validation);
        let marks = Marks::new(&painter.device, window_format);
        watch.end()?;
        Ok(Self { enlarger, marks, picture: painter.create_picture(1, 1) })
    }

    pub(crate) fn show(
        &mut self,
        painter: &Painter,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        marks: &[TouchMark],
        window: &wgpu::Texture,
    ) {
        let (width, height) = painter.picture_size((window.width(), window.height()));
        if (self.picture.width(), self.picture.height()) != (width, height) {
            self.picture = painter.create_picture(width, height);
        }
        painter.draw(encoder, frame, &self.picture, false);
        let mut pass = self.enlarger.copy(&painter.device, encoder, &self.picture, window);
        self.marks.draw(painter, &mut pass, marks, window.size());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_grows_by_a_whole_number_and_stays_in_the_middle() {
        let place = |(width, height), (to_width, to_height)| {
            let size = |width, height| wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
            place_of(size(width, height), size(to_width, to_height))[..3].to_vec()
        };
        assert_eq!(place((320, 180), (1920, 1080)), [0, 0, 6]);
        assert_eq!(place((320, 180), (1000, 700)), [20, 80, 3]);
        assert_eq!(place((320, 180), (300, 181)), [-10, 0, 1], "it is cut by both sides");
        assert_eq!(place((65, 33), (65, 33)), [0, 0, 1]);
    }
}
