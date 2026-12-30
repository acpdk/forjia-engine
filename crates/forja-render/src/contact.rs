use crate::view::{Stage, Views};

/// Light that reaches each place, from 0 to 1, and its distance to the camera.
const SHADE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Darkens the corners and what is under things, from the depth of the picture.
pub(crate) struct Contact {
    measure: wgpu::RenderPipeline,
    smooth: wgpu::RenderPipeline,
    from_sky: wgpu::RenderPipeline,
}

impl Contact {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "contact", include_str!("contact.wgsl"));
        let pipeline = |entry_point, sample_type| {
            let source = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("contact"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("contact"),
                bind_group_layouts: &[Some(&views.layout), Some(&source)],
                immediate_size: 0,
            });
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
                    targets: &[Some(wgpu::ColorTargetState {
                        format: SHADE,
                        blend: (entry_point == "from_sky").then_some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent::REPLACE,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        Self {
            measure: pipeline("measure", wgpu::TextureSampleType::Depth),
            from_sky: pipeline("from_sky", wgpu::TextureSampleType::Depth),
            smooth: pipeline("smooth_out", wgpu::TextureSampleType::Float { filterable: false }),
        }
    }

    /// EXPERIMENT: adds to `target` the light of a direction of the sky.
    pub(crate) fn add_sky(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        depths: &wgpu::TextureView,
        target: &wgpu::TextureView,
    ) {
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky"),
            layout: &self.from_sky.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(depths),
            }],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sky"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.from_sky);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &bindings, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Writes in `target` the shade of a picture with this depth, whose camera is in `view`.
    pub(crate) fn shade(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        depth: &wgpu::Texture,
        target: &wgpu::TextureView,
    ) {
        let depths = depth.create_view(&Default::default());
        let rough = create_shade(device, depth.size());
        for (pipeline, source, target) in
            [(&self.measure, &depths, &rough), (&self.smooth, &rough, target)]
        {
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("contact"),
                layout: &pipeline.get_bind_group_layout(1),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(source),
                }],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("contact"),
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
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &bindings, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

pub(crate) fn create_shade(device: &wgpu::Device, size: wgpu::Extent3d) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("contact"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SHADE,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
