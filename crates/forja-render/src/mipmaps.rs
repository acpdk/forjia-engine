use std::cell::OnceCell;

use forja_assets::Texture;

const BYTES_PER_PIXEL: u32 = 4;

/// Puts textures in the graphics card with smaller copies of each, so far surfaces do not flicker.
pub(crate) struct Mipmaps {
    color: wgpu::RenderPipeline,
    data: wgpu::RenderPipeline,
    /// Made when it is first needed.
    mixed: OnceCell<wgpu::RenderPipeline>,
    shader: wgpu::ShaderModule,
}

/// What the numbers of a texture are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Colours in sRGB.
    Color,
    /// Colours in sRGB already multiplied by their opacity.
    Mixed,
    /// Plain numbers.
    Data,
}

impl Mipmaps {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("mipmap.wgsl"));
        let pipeline = |kind| create_pipeline(device, &shader, kind);
        let (color, data) = (pipeline(Kind::Color), pipeline(Kind::Data));
        Self { color, data, mixed: OnceCell::new(), shader }
    }

    /// Uploads `texture`.
    pub(crate) fn upload(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &Texture,
        kind: Kind,
    ) -> wgpu::Texture {
        let size = wgpu::Extent3d {
            width: texture.width,
            height: texture.height,
            depth_or_array_layers: 1,
        };
        let levels = size.max_mips(wgpu::TextureDimension::D2);
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("texture"),
            size,
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: format_of(kind),
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            // How its bytes are read to compress them.
            view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
            texture_binding_view_dimension: None,
        });
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(texture.width.saturating_mul(BYTES_PER_PIXEL)),
            rows_per_image: None,
        };
        queue.write_texture(target.as_image_copy(), &texture.rgba, layout, size);
        let mut encoder = device.create_command_encoder(&Default::default());
        for level in 1..levels {
            self.shrink(device, &mut encoder, &target, (level, kind));
        }
        queue.submit([encoder.finish()]);
        target
    }

    /// Fills a level with the one above it at half the size.
    fn shrink(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        (level, kind): (u32, Kind),
    ) {
        let view = |level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let pipeline = match kind {
            Kind::Color => &self.color,
            Kind::Data => &self.data,
            Kind::Mixed => {
                self.mixed.get_or_init(|| create_pipeline(device, &self.shader, Kind::Mixed))
            }
        };
        let larger = view(level.saturating_sub(1));
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mipmaps"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&larger),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mipmaps"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view(level),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    kind: Kind,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("mipmaps"),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: None,
            compilation_options: wgpu::PipelineCompilationOptions {
                constants: &[("IS_COLOR", f64::from(u8::from(kind == Kind::Color)))],
                ..Default::default()
            },
            targets: &[Some(format_of(kind).into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn format_of(kind: Kind) -> wgpu::TextureFormat {
    if kind == Kind::Data {
        wgpu::TextureFormat::Rgba8Unorm
    } else {
        wgpu::TextureFormat::Rgba8UnormSrgb
    }
}
