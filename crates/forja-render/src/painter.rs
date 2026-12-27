use std::collections::BTreeMap;

use forja_assets::Model;

use crate::error::gpu;
use crate::frame::item_bytes;
use crate::models::Models;
use crate::{Frame, RenderError};

use wgpu::util::DeviceExt;

pub(crate) const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// `screen.rs` also reads the bytes of a picture as they are.
const PICTURE_VIEWS: [wgpu::TextureFormat; 1] = [wgpu::TextureFormat::Rgba8Unorm];
const BYTES_PER_ITEM: u64 = 56;
const VERTICES_PER_BOX: u32 = 36;
/// Bands, slices and vertices of each patch in `item.wgsl`.
const VERTICES_PER_ROUND_ITEM: u32 = 13 * 24 * 6;

/// Every picture has this format, whether it ends in a file or in a window: sRGB with 8 bits.
pub(crate) const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Draws frames on textures of its own.
pub(crate) struct Painter {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) adapter: wgpu::Adapter,
    pipeline: wgpu::RenderPipeline,
    models: Models,
}

impl Painter {
    /// Opens the best graphics device, or a software one when there is no other. With a surface,
    /// one that can show pictures on it.
    pub(crate) async fn new(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
    ) -> Result<Self, RenderError> {
        let options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        };
        let adapter = instance
            .request_adapter(&options)
            .await
            .map_err(|error| RenderError::NoAdapter(error.to_string()))?;
        let (device, queue) =
            adapter.request_device(&wgpu::DeviceDescriptor::default()).await.map_err(gpu)?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = create_pipeline(&device);
        let models = Models::new(&device);
        scope.pop().await.map_or(Ok(()), |error| Err(gpu(error)))?;
        Ok(Self { device, queue, adapter, pipeline, models })
    }

    /// Prepares models to be drawn by name, instead of the ones there were.
    pub(crate) fn load_models(
        &mut self,
        models: &BTreeMap<String, Model>,
    ) -> Result<(), RenderError> {
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = self.models.load(&self.device, &self.queue, models);
        let mistake = pollster::block_on(scope.pop());
        let mistake = mistake.or(pollster::block_on(memory.pop()));
        mistake.map_or(result, |error| Err(gpu(error)))
    }

    /// Refuses a picture that would take too long.
    pub(crate) fn check_work(&self, frame: &Frame) -> Result<(), RenderError> {
        self.models.check_work(frame)
    }

    pub(crate) fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        picture: &wgpu::Texture,
    ) {
        let (width, height) = (picture.width(), picture.height());
        let depth = self.create_texture(DEPTH, wgpu::TextureUsages::empty(), &[], width, height);
        let view = picture.create_view(&Default::default());
        let buffer = |label, contents: &[u8], usage| {
            let descriptor =
                wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage };
            self.device.create_buffer_init(&descriptor)
        };
        let camera =
            buffer("camera", &frame.camera_bytes(width, height), wgpu::BufferUsages::UNIFORM);
        let (item_bytes, boxes, round) = item_bytes(&self.models.items_of(frame));
        let items = buffer("items", &item_bytes, wgpu::BufferUsages::VERTEX);
        let models = self.models.prepare(&self.device, frame, &camera);
        let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera.as_entire_binding() }],
        });
        let [r, g, b] = frame.background.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("items"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth.create_view(&Default::default()),
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        let count = boxes.saturating_add(round);
        if count > 0 {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.set_vertex_buffer(0, items.slice(..));
            pass.draw(0..VERTICES_PER_BOX, 0..boxes);
            pass.draw(0..VERTICES_PER_ROUND_ITEM, boxes..count);
        }
        self.models.draw(&mut pass, &models);
    }

    /// A place to draw, that a window can show and a file can hold.
    pub(crate) fn create_picture(&self, width: u32, height: u32) -> wgpu::Texture {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
        self.create_texture(COLOR, usage, &PICTURE_VIEWS, width, height)
    }

    fn create_texture(
        &self,
        format: wgpu::TextureFormat,
        extra_usage: wgpu::TextureUsages,
        view_formats: &[wgpu::TextureFormat],
        width: u32,
        height: u32,
    ) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | extra_usage,
            view_formats,
            texture_binding_view_dimension: None,
        })
    }
}

fn create_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("item.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("items"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_PER_ITEM,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3, 1 => Float32x4, 2 => Float32x3, 3 => Float32x3, 4 => Float32
                ],
            })],
        },
        primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            targets: &[Some(COLOR.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}
