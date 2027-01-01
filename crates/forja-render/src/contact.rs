use wgpu::util::DeviceExt as _;

use crate::device::Device;
use crate::frame::to_bytes;
use crate::rain::FromAbove;
use crate::view::{Stage, Views};

/// For each place: the light from all sides that reaches it, from 0 to 1, its distance to the camera,
/// the share of the sun that something close hides, and how much of the rain falls there.
const SHADE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The same before neighbours are joined: the distance is below 0 where something hides the sun.
const ROUGH: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// Darkens the corners and what is under things, from the depth of the picture.
pub(crate) struct Contact {
    measure: wgpu::RenderPipeline,
    smooth: wgpu::RenderPipeline,
    smooth_more: wgpu::RenderPipeline,
    smooth_in_rain: wgpu::RenderPipeline,
}

impl Contact {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let shader = Stage::compile(device, "contact", include_str!("contact.wgsl"));
        let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let pipeline = |entry_point, entries: &[_], format: wgpu::TextureFormat| {
            let source = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("contact"),
                entries,
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("contact"),
                bind_group_layouts: &[Some(&views.layout), Some(&source)],
                immediate_size: 0,
            });
            crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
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
        let depth = |binding| texture(binding, wgpu::TextureSampleType::Depth);
        let rough = texture(0, wgpu::TextureSampleType::Float { filterable: false });
        let matrix = wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        Self {
            measure: pipeline("measure", &[depth(0)], ROUGH),
            smooth: pipeline("smooth_out", &[rough], SHADE),
            smooth_more: pipeline("smooth_more", &[rough], SHADE),
            smooth_in_rain: pipeline("smooth_in_rain", &[rough, depth(1), matrix], SHADE),
        }
    }

    /// Writes in `target` the shade of a picture with this depth, whose camera is in `view`. `rain` is what it
    /// sees from above and the way from the scene to it.
    pub(crate) fn shade(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        depth: &wgpu::Texture,
        target: &wgpu::TextureView,
        rain: Option<FromAbove<'_>>,
    ) {
        let depths = depth.create_view(&Default::default());
        let rough = create(device, depth.size(), ROUGH);
        let rain = rain.map(|(map, matrix)| {
            let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rain"),
                contents: &to_bytes(&matrix.to_cols_array()),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            (map, numbers)
        });
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let of_rain: Vec<_> = rain
            .iter()
            .flat_map(|(map, numbers)| {
                [
                    entry(1, wgpu::BindingResource::TextureView(map)),
                    entry(2, numbers.as_entire_binding()),
                ]
            })
            .collect();
        let smooth = if rain.is_some() { &self.smooth_in_rain } else { &self.smooth };
        let smoothed = create_shade(device, depth.size());
        for (pipeline, source, others, target) in [
            (&self.measure, &depths, &[][..], &rough),
            (smooth, &rough, &of_rain, &smoothed),
            (&self.smooth_more, &smoothed, &[], target),
        ] {
            let mut entries = vec![entry(0, wgpu::BindingResource::TextureView(source))];
            entries.extend_from_slice(others);
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("contact"),
                layout: &pipeline.get_bind_group_layout(1),
                entries: &entries,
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
