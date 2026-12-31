use crate::view::{Stage, Views};

/// For each place: the light from all sides that reaches it, from 0 to 1, its distance to the camera,
/// and the share of the sun that something close hides.
const SHADE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The same before neighbours are joined: the distance is below 0 where something hides the sun.
const ROUGH: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// Darkens the corners and what is under things, from the depth of the picture.
pub(crate) struct Contact {
    measure: wgpu::RenderPipeline,
    smooth: wgpu::RenderPipeline,
    smooth_more: wgpu::RenderPipeline,
}

impl Contact {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "contact", include_str!("contact.wgsl"));
        let pipeline = |entry_point, sample_type, format: wgpu::TextureFormat| {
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
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let plain = wgpu::TextureSampleType::Float { filterable: false };
        Self {
            measure: pipeline("measure", wgpu::TextureSampleType::Depth, ROUGH),
            smooth: pipeline("smooth_out", plain, SHADE),
            smooth_more: pipeline("smooth_more", plain, SHADE),
        }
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
        let rough = create(device, depth.size(), ROUGH);
        let smooth = create_shade(device, depth.size());
        for (pipeline, source, target) in [
            (&self.measure, &depths, &rough),
            (&self.smooth, &rough, &smooth),
            (&self.smooth_more, &smooth, target),
        ] {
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
    create(device, size, SHADE)
}

fn create(
    device: &wgpu::Device,
    size: wgpu::Extent3d,
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("contact"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
