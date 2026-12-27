use wgpu::TextureFormat;

use crate::error::gpu;
use crate::painter::{COLOR, Painter};
use crate::{Frame, RenderError};

/// Formats a window may have, best first. They hold 8 bits per colour, as a finished picture does.
const FORMATS: [TextureFormat; 4] = [
    TextureFormat::Bgra8Unorm,
    TextureFormat::Rgba8Unorm,
    TextureFormat::Bgra8UnormSrgb,
    TextureFormat::Rgba8UnormSrgb,
];

/// Draws pictures and copies them to a window without changing their colours.
pub(crate) struct Screen {
    pipeline: wgpu::RenderPipeline,
    /// How the shader reads a picture. A window that is not sRGB gets its bytes as they are; one
    /// that is encodes what it gets, so the shader reads the picture decoded.
    picture_format: TextureFormat,
    /// It has the size of the last window.
    picture: wgpu::Texture,
}

impl Screen {
    /// The format to use in a window that offers `offered`.
    pub(crate) fn choose_format(offered: &[TextureFormat]) -> Option<TextureFormat> {
        FORMATS.into_iter().find(|format| offered.contains(format))
    }

    pub(crate) fn new(
        painter: &Painter,
        window_format: TextureFormat,
    ) -> Result<Self, RenderError> {
        let device = &painter.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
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
                targets: &[Some(window_format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let picture_format = if window_format == window_format.remove_srgb_suffix() {
            COLOR.remove_srgb_suffix()
        } else {
            COLOR
        };
        let picture = painter.create_picture(1, 1);
        let screen = Self { pipeline, picture_format, picture };
        pollster::block_on(scope.pop()).map_or(Ok(screen), |error| Err(gpu(error)))
    }

    pub(crate) fn show(
        &mut self,
        painter: &Painter,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        window: &wgpu::Texture,
    ) {
        if self.picture.size() != window.size() {
            self.picture = painter.create_picture(window.width(), window.height());
        }
        painter.draw(encoder, frame, &self.picture);
        let picture = self.picture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.picture_format),
            ..Default::default()
        });
        let bindings = painter.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&picture),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &window.create_view(&Default::default()),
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
    }
}
