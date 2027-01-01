use forja_schema::MAX_COLORS;
use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::painter::COLOR;

/// Gives every pixel of a picture the nearest colour of a list.
pub(crate) struct Palette {
    pipeline: wgpu::RenderPipeline,
    colors: wgpu::Buffer,
}

impl Palette {
    /// `colors` are red, green and blue of sRGB, [`MAX_COLORS`] at most.
    pub(crate) fn new(device: &wgpu::Device, colors: &[[u8; 3]]) -> Self {
        let shader = crate::log_made::module(device, wgpu::include_wgsl!("palette.wgsl"));
        let pipeline = crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
            label: Some("palette"),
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
                // Writes the bytes of the palette as they are.
                targets: &[Some(COLOR.remove_srgb_suffix().into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let used = colors.iter().take(MAX_COLORS);
        let count = u32::try_from(used.len()).unwrap_or_default();
        let entries = used.flat_map(|color| {
            let bytes = color.map(|channel| f32::from(channel) / 255.0);
            let [l, a, b] = oklab(bytes.map(to_linear).into()).to_array();
            let [red, green, blue] = bytes;
            [l, a, b, 0.0, red, green, blue, 0.0]
        });
        let mut numbers: Vec<f32> = entries.collect();
        numbers.resize(MAX_COLORS.saturating_mul(8), 0.0);
        let mut contents = to_bytes(&numbers);
        contents.extend([count, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes));
        let colors = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("palette"),
            contents: &contents,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        Self { pipeline, colors }
    }

    /// Copies `from` to `to`, of the same size, with the colours of the palette.
    pub(crate) fn apply(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        from: &wgpu::Texture,
        to: &wgpu::Texture,
    ) {
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("palette"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &from.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry { binding: 1, resource: self.colors.as_entire_binding() },
            ],
        });
        let target = to.create_view(&wgpu::TextureViewDescriptor {
            format: Some(COLOR.remove_srgb_suffix()),
            ..Default::default()
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("palette"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target,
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

#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn to_linear(channel: f32) -> f32 {
    if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
}

/// Björn Ottosson's Oklab, from linear RGB. The same as `oklab` in palette.wgsl.
#[allow(clippy::disallowed_methods, reason = "only the picture depends on it")]
fn oklab(color: Vec3) -> Vec3 {
    let cones = Vec3::new(
        color.dot(Vec3::new(0.412_221_47, 0.536_332_55, 0.051_445_995)),
        color.dot(Vec3::new(0.211_903_5, 0.680_699_5, 0.107_396_96)),
        color.dot(Vec3::new(0.088_302_46, 0.281_718_85, 0.629_978_7)),
    );
    let cones = Vec3::from(cones.to_array().map(f32::cbrt));
    Vec3::new(
        cones.dot(Vec3::new(0.210_454_26, 0.793_617_8, -0.004_072_047)),
        cones.dot(Vec3::new(1.977_998_5, -2.428_592_2, 0.450_593_7)),
        cones.dot(Vec3::new(0.025_904_037, 0.782_771_77, -0.808_675_77)),
    )
}
