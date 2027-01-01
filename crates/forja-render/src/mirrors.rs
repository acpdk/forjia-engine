use forja_schema::Camera;
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::device::Device;
use crate::finish::create_step;
use crate::frame::to_bytes;
use crate::painter::LIGHT;
use crate::picture_device::PictureDevice;
use crate::reflections::SHARE;
use crate::settle::Settle;
use crate::small_world;
use crate::view::{Stage, Views};

/// Adds to a picture what its shiny surfaces reflect of it.
pub(crate) struct Mirrors {
    trace: wgpu::RenderPipeline,
    with_flat: wgpu::RenderPipeline,
    pipeline: wgpu::RenderPipeline,
    /// Writes what they reflect alone, for `settle`.
    apart: wgpu::RenderPipeline,
    settle: Settle,
    nothing: wgpu::TextureView,
    sampler: wgpu::Sampler,
}

/// The shiny surfaces of a picture: where each one looks with its roughness, and the share of what
/// it reflects that is seen.
pub(crate) struct Surfaces {
    pub(crate) normals: wgpu::TextureView,
    pub(crate) shares: wgpu::TextureView,
}

impl Surfaces {
    pub(crate) fn new(device: &PictureDevice, size: (u32, u32)) -> Self {
        let [normals, shares] = [LIGHT, SHARE].map(|format| device.take_step(format, size));
        Self { normals, shares }
    }
}

impl Mirrors {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let shader = {
            let source = concat!(
                include_str!("picture_rays.wgsl"),
                include_str!("small_world.wgsl"),
                include_str!("mirrors.wgsl")
            );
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
            bind_group_layouts: &[
                Some(&views.layout),
                Some(&sources),
                Some(&small_world::layout(device)),
            ],
            immediate_size: 0,
        });
        let pipeline = |entry_point, targets: &[Option<wgpu::ColorTargetState>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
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
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let light = || Some(LIGHT.into());
        let trace = pipeline("trace", &[light(), light()]);
        let with_flat = pipeline("with_flat", &[light()]);
        let apart = pipeline("apart", &[light()]);
        let pipeline = pipeline("fragment", &[light()]);
        let nothing = create_step(device, LIGHT, (1, 1));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mirrors"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let settle = Settle::new(device);
        Self { trace, with_flat, pipeline, apart, settle, nothing, sampler }
    }

    /// Writes in `target` the picture `light` with its reflections. Its camera is in `view`, and
    /// `matrix` goes from the scene to it. It may have flat drawings, which are not in `small`.
    /// With `follows` it joins them to those of the last picture, seen by that camera.
    pub(crate) fn draw(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (view, matrix): (&wgpu::BindGroup, Mat4),
        (light, depth, surfaces): (&wgpu::TextureView, &wgpu::TextureView, &Surfaces),
        (small, size, has_flat): (&wgpu::BindGroup, (u32, u32), bool),
        (target, follows): (&wgpu::TextureView, Option<&Camera>),
    ) {
        // In 64 bits, because far things are only told apart by the last digits.
        let to_scene = matrix.as_dmat4().inverse().as_mat4();
        let to_scene = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mirrors"),
            contents: &to_bytes(&to_scene.to_cols_array()),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let [found, ways] = [0, 1].map(|_| device.take_step(LIGHT, size));
        let flat = has_flat.then(|| device.take_step(LIGHT, size));
        let mut steps = vec![(&self.trace, [&self.nothing; 2], vec![&found, &ways])];
        if let Some(flat) = &flat {
            steps.push((&self.with_flat, [&found, &ways], vec![flat]));
        }
        let apart = follows.map(|_| device.take_step(LIGHT, size));
        let (pipeline, last) =
            apart.as_ref().map_or((&self.pipeline, target), |it| (&self.apart, it));
        steps.push((pipeline, [flat.as_ref().unwrap_or(&found), &ways], vec![last]));
        for (pipeline, [screen, copy], targets) in steps {
            let entries = [
                to_scene.as_entire_binding(),
                wgpu::BindingResource::TextureView(depth),
                wgpu::BindingResource::TextureView(light),
                wgpu::BindingResource::Sampler(&self.sampler),
                wgpu::BindingResource::TextureView(&surfaces.normals),
                wgpu::BindingResource::TextureView(&surfaces.shares),
                wgpu::BindingResource::TextureView(screen),
                wgpu::BindingResource::TextureView(copy),
            ];
            let entries: Vec<_> = (0..)
                .zip(entries)
                .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
                .collect();
            let sources = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mirrors"),
                layout: &pipeline.get_bind_group_layout(1),
                entries: &entries,
            });
            let targets: Vec<_> = targets
                .into_iter()
                .map(|view| {
                    Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })
                })
                .collect();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mirrors"),
                color_attachments: &targets,
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &sources, &[]);
            pass.set_bind_group(2, small, &[]);
            pass.draw(0..3, 0..1);
        }
        match follows.zip(apart.as_ref()) {
            Some((camera, apart)) => {
                let fresh = (light, depth, surfaces, apart);
                self.settle.join(device, encoder, (camera, matrix, size), fresh, target);
            }
            None => self.settle.forget(),
        }
    }

    /// The next picture follows none.
    pub(crate) fn forget(&self) {
        self.settle.forget();
    }
}
