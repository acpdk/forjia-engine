//! EXPERIMENT, not for `main`: computes fewer pixels where the player does not look or would not notice.
//! `FORJA_FOCUS=threshold,corners,contrast,motion,rate` turns it on, and
//! `FORJA_FOCUS_AT=x,y,z,radius` says where the character is.
use std::sync::OnceLock;

use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::finish::{create_step, fill};
use crate::frame::to_bytes;
use crate::painter::{DEPTH, LIGHT};

fn numbers_of(name: &str) -> Option<Vec<f32>> {
    let text = std::env::var(name).ok()?;
    Some(text.split(',').filter_map(|it| it.parse().ok()).collect())
}

fn options() -> Option<[f32; 5]> {
    static OPTIONS: OnceLock<Option<[f32; 5]>> = OnceLock::new();
    *OPTIONS.get_or_init(|| numbers_of("FORJA_FOCUS")?.try_into().ok())
}

pub(crate) fn is_on() -> bool {
    options().is_some()
}

/// Joins what says which pixels are skipped to a shader.
pub(crate) fn source(source: &str) -> String {
    [include_str!("focus.wgsl"), source].concat()
}

pub(crate) struct Focus {
    choose: wgpu::RenderPipeline,
    mask: wgpu::RenderPipeline,
    fill: wgpu::RenderPipeline,
}

/// The last picture, and how to go to it.
pub(crate) struct Before {
    pub(crate) light: wgpu::TextureView,
    pub(crate) depth: wgpu::TextureView,
    pub(crate) to_last: Mat4,
    pub(crate) count: u32,
}

fn pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    name: &str,
    color: Option<wgpu::TextureFormat>,
    depth: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(name),
        layout: None,
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: depth.then(|| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(name),
            compilation_options: Default::default(),
            // The mask is drawn in a pass that has light, and leaves it alone.
            targets: &[Some(wgpu::ColorTargetState {
                format: color.unwrap_or(LIGHT),
                blend: None,
                write_mask: if color.is_some() {
                    wgpu::ColorWrites::ALL
                } else {
                    wgpu::ColorWrites::empty()
                },
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Focus {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let compile = |text: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("focus"),
                source: wgpu::ShaderSource::Wgsl(text.into()),
            })
        };
        let shader = compile(source(include_str!("focus_mask.wgsl")));
        let rates = compile(include_str!("focus_rates.wgsl").to_owned());
        Self {
            choose: pipeline(device, &rates, "choose", Some(LIGHT), false),
            mask: pipeline(device, &shader, "mask", None, true),
            fill: pipeline(device, &shader, "fill", Some(LIGHT), true),
        }
    }

    /// The rate of each tile for a picture of `size`.
    pub(crate) fn choose(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        before: &Before,
        matrix: Mat4,
        (width, height): (u32, u32),
    ) -> Option<wgpu::TextureView> {
        let [threshold, corners, contrast, motion, rate] = options()?;
        let mut character = [0.0; 4];
        if let Some([x, y, z, radius]) =
            numbers_of("FORJA_FOCUS_AT").and_then(|it| <[f32; 4]>::try_from(it).ok())
        {
            let clip = matrix * Vec3::new(x, y, z).extend(1.0);
            if clip.w > 0.0 {
                // From metres to heights of the picture.
                let zoom = matrix.row(1).truncate().length() / clip.w / 2.0;
                character =
                    [(clip.x / clip.w + 1.0) / 2.0, (1.0 - clip.y / clip.w) / 2.0, radius * zoom, 1.0];
            }
        }
        let mut numbers = before.to_last.to_cols_array().to_vec();
        numbers.extend(character);
        numbers.extend([before.count as f32, width as f32 / height as f32, threshold, corners]);
        numbers.extend([contrast, motion, rate, height as f32]);
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("focus"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let target = create_step(device, LIGHT, (width.div_ceil(16), height.div_ceil(16)));
        let view = wgpu::BindingResource::TextureView;
        let entries = if rate >= 0.0 || contrast + motion >= 0.0 {
            vec![(0, view(&before.light)), (1, view(&before.depth)), (2, numbers.as_entire_binding())]
        } else {
            Vec::new()
        };
        fill(device, encoder, &self.choose, &entries, (&target, 0.0));
        Some(target)
    }

    /// Leaves out the skipped pixels of a pass that begins.
    pub(crate) fn mask(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        rates: &wgpu::TextureView,
        view: &wgpu::BindGroup,
    ) {
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("focus"),
            layout: &self.mask.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::TextureView(rates),
            }],
        });
        pass.set_pipeline(&self.mask);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
        pass.set_bind_group(0, view, &[]);
    }

    /// Writes in `target` the light with its holes filled, and returns the depth without them.
    pub(crate) fn fill(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (light, depth, rates): (&wgpu::TextureView, &wgpu::TextureView, &wgpu::TextureView),
        (target, size): (&wgpu::TextureView, (u32, u32)),
    ) -> wgpu::TextureView {
        let whole = create_step(device, DEPTH, size);
        let entries = [(0, light), (1, depth), (8, rates)].map(|(binding, view)| {
            wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
        });
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("focus"),
            layout: &self.fill.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("focus"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &whole,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(&self.fill);
        pass.set_bind_group(0, &bindings, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        whole
    }
}
