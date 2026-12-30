use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::finish::create_step;
use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::reflections::SHARE;
use crate::view::{Stage, Views};

/// Adds to a picture what its shiny surfaces reflect of it.
pub(crate) struct Mirrors {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

/// The shiny surfaces of a picture: where each one looks with its roughness, and the share of what
/// it reflects that is seen.
pub(crate) struct Surfaces {
    pub(crate) normals: wgpu::TextureView,
    pub(crate) shares: wgpu::TextureView,
}

impl Surfaces {
    pub(crate) fn new(device: &wgpu::Device, size: (u32, u32)) -> Self {
        let [normals, shares] = [LIGHT, if crate::sparse::is_on() { LIGHT } else { SHARE }].map(|format| create_step(device, format, size));
        Self { normals, shares }
    }
}

impl Mirrors {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = {
            let source = concat!(include_str!("picture_rays.wgsl"), include_str!("mirrors.wgsl"));
            Stage::compile(device, "mirrors", source)
        };
        let texture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let smooth = texture(wgpu::TextureSampleType::Float { filterable: true });
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let entries = [
            numbers,
            texture(wgpu::TextureSampleType::Depth),
            smooth,
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            smooth,
            smooth,
        ];
        let entries: Vec<_> = (0..)
            .zip(entries)
            .map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty,
                count: None,
            })
            .collect();
        let sources = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mirrors"),
            entries: &entries,
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mirrors"),
            bind_group_layouts: &[Some(&views.layout), Some(&sources)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mirrors"),
            layout: Some(&layout),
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
                targets: &[Some(LIGHT.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mirrors"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, sampler }
    }

    /// Writes in `target` the picture `light` with its reflections. Its camera is in `view`, and
    /// `matrix` goes from the scene to it.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (view, matrix): (&wgpu::BindGroup, Mat4),
        (light, depth, surfaces): (&wgpu::TextureView, &wgpu::TextureView, &Surfaces),
        target: &wgpu::TextureView,
    ) {
        // In 64 bits, because far things are only told apart by the last digits.
        let to_scene = matrix.as_dmat4().inverse().as_mat4();
        let to_scene = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mirrors"),
            contents: &to_bytes(&to_scene.to_cols_array()),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let entries = [
            to_scene.as_entire_binding(),
            wgpu::BindingResource::TextureView(depth),
            wgpu::BindingResource::TextureView(light),
            wgpu::BindingResource::Sampler(&self.sampler),
            wgpu::BindingResource::TextureView(&surfaces.normals),
            wgpu::BindingResource::TextureView(&surfaces.shares),
        ];
        let entries: Vec<_> = (0..)
            .zip(entries)
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let sources = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mirrors"),
            layout: &self.pipeline.get_bind_group_layout(1),
            entries: &entries,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mirrors"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &sources, &[]);
        pass.draw(0..3, 0..1);
    }
}
