use std::cell::{OnceCell, RefCell};

use forja_schema::{Camera, Projection};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::finish::create_step;
use crate::frame::to_bytes;
use crate::mirrors::Surfaces;
use crate::painter::{DEPTH, LIGHT};
use crate::picture_device::PictureDevice;

/// Joins what the shiny surfaces of each picture reflect to that of those before.
pub(crate) struct Settle {
    /// Made with the first picture that is joined.
    pipeline: OnceCell<wgpu::RenderPipeline>,
    /// Take the place of the last picture in the first one.
    nothing: [wgpu::TextureView; 2],
    last: RefCell<Option<Kept>>,
}

/// What the next picture needs of the last one.
struct Kept {
    light: wgpu::TextureView,
    depth: wgpu::TextureView,
    normals: wgpu::TextureView,
    /// From the scene to it.
    matrix: Mat4,
}

/// The picture, its depth, its shiny surfaces and what they reflect.
pub(crate) type Fresh<'a> =
    (&'a wgpu::TextureView, &'a wgpu::TextureView, &'a Surfaces, &'a wgpu::TextureView);

impl Settle {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let nothing = [LIGHT, DEPTH].map(|format| create_step(device, format, (1, 1)));
        Self { pipeline: OnceCell::new(), nothing, last: RefCell::default() }
    }

    pub(crate) fn forget(&self) {
        self.last.take();
    }

    /// Writes in `target` the picture with what it reflects. `matrix` goes from the scene to it.
    pub(crate) fn join(
        &self,
        device: &PictureDevice,
        encoder: &mut wgpu::CommandEncoder,
        (camera, matrix, size): (&Camera, Mat4, (u32, u32)),
        (light, depth, surfaces, reflected): Fresh<'_>,
        target: &wgpu::TextureView,
    ) {
        // It may have another size: play changes the resolution.
        let last = self.last.take();
        let before = last.as_ref().map_or(matrix, |last| last.matrix);
        // In 64 bits, because far things are only told apart by the last digits.
        let back = |matrix: Mat4| matrix.as_dmat4().inverse().as_mat4();
        let place = Vec3::from(camera.position);
        let eye = match camera.projection {
            Projection::Perspective { .. } => place.extend(1.0),
            _ => (Vec3::from(camera.target) - place).extend(0.0),
        };
        let mut numbers = Vec::new();
        for matrix in [back(matrix), before, back(before)] {
            numbers.extend(matrix.to_cols_array());
        }
        numbers.extend(eye.to_array());
        numbers.extend([if last.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("settle"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let [no_light, no_depth] = &self.nothing;
        let (last_light, last_depth, last_normals) = last
            .as_ref()
            .map_or((no_light, no_depth, no_light), |it| (&it.light, &it.depth, &it.normals));
        let textures = [
            light,
            &surfaces.shares,
            reflected,
            depth,
            &surfaces.normals,
            last_light,
            last_depth,
            last_normals,
        ];
        let textures = textures.into_iter().map(wgpu::BindingResource::TextureView);
        let entries: Vec<_> = (0..)
            .zip(std::iter::once(numbers.as_entire_binding()).chain(textures))
            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
            .collect();
        let pipeline = self.pipeline.get_or_init(|| create_pipeline(device));
        let sources = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("settle"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let kept = device.take_step(LIGHT, size);
        let targets = [target, &kept].map(|view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("settle"),
            color_attachments: &targets,
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &sources, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        for view in [&kept, depth, &surfaces.normals] {
            device.keep(view);
        }
        let (depth, normals) = (depth.clone(), surfaces.normals.clone());
        self.last.replace(Some(Kept { light: kept, depth, normals, matrix }));
    }
}

fn create_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("settle.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("settle"),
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
            targets: &[Some(LIGHT.into()), Some(LIGHT.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}
