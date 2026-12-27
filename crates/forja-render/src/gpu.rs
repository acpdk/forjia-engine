use std::fmt;

use wgpu::util::DeviceExt;

use crate::{Frame, Image};

/// Largest width or height of a picture, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 4096;

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const BYTES_PER_PIXEL: u32 = 4;
const BYTES_PER_BOX: u64 = 36;
const VERTICES_PER_BOX: u32 = 36;

/// Why there is no picture.
#[derive(Debug)]
pub enum RenderError {
    /// This computer has no graphics driver, not even a software one.
    NoAdapter(String),
    /// The size is 0 or above [`MAX_IMAGE_SIDE`].
    BadSize(u32, u32),
    /// The graphics driver refused the work.
    Gpu(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(reason) => write!(f, "no graphics driver found: {reason}"),
            Self::BadSize(width, height) => {
                write!(f, "{width}x{height} is not between 1x1 and {MAX_IMAGE_SIDE} pixels a side")
            }
            Self::Gpu(reason) => write!(f, "the graphics driver failed: {reason}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// A graphics device ready to draw.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    adapter_name: String,
}

impl Renderer {
    /// Opens the best graphics device, or a software one when there is no other.
    ///
    /// # Errors
    /// [`RenderError::NoAdapter`] without a driver, [`RenderError::Gpu`] when it refuses to start.
    pub fn new() -> Result<Self, RenderError> {
        pollster::block_on(async {
            let instance = wgpu::Instance::default();
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions::default())
                .await
                .map_err(|error| RenderError::NoAdapter(error.to_string()))?;
            let (device, queue) =
                adapter.request_device(&wgpu::DeviceDescriptor::default()).await.map_err(gpu)?;
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let pipeline = create_pipeline(&device);
            scope.pop().await.map_or(Ok(()), |error| Err(gpu(error)))?;
            Ok(Self { device, queue, pipeline, adapter_name: adapter.get_info().name })
        })
    }

    /// Name of the graphics device, which decides the exact pixels.
    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    /// Draws `frame`.
    ///
    /// # Errors
    /// [`RenderError::BadSize`] or [`RenderError::Gpu`].
    pub fn render(&self, frame: &Frame, width: u32, height: u32) -> Result<Image, RenderError> {
        let sides = 1..=MAX_IMAGE_SIDE;
        if !sides.contains(&width) || !sides.contains(&height) {
            return Err(RenderError::BadSize(width, height));
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let target = self.create_texture(COLOR, wgpu::TextureUsages::COPY_SRC, width, height);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.draw(&mut encoder, frame, &target);
        let row_bytes = width.saturating_mul(BYTES_PER_PIXEL);
        let padded_row_bytes = row_bytes.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let pixels = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pixels"),
            size: u64::from(padded_row_bytes).saturating_mul(u64::from(height)),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(padded_row_bytes),
            rows_per_image: None,
        };
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &pixels, layout },
            target.size(),
        );
        self.queue.submit([encoder.finish()]);
        pollster::block_on(scope.pop()).map_or(Ok(()), |error| Err(gpu(error)))?;
        let padded = self.read(&pixels)?;
        let rows = padded.chunks(padded_row_bytes as usize);
        let rgba = rows.flat_map(|row| row.iter().take(row_bytes as usize)).copied().collect();
        Ok(Image { width, height, rgba })
    }

    fn draw(&self, encoder: &mut wgpu::CommandEncoder, frame: &Frame, target: &wgpu::Texture) {
        let (width, height) = (target.width(), target.height());
        let depth = self.create_texture(DEPTH, wgpu::TextureUsages::empty(), width, height);
        let buffer = |label, contents: &[u8], usage| {
            let descriptor =
                wgpu::util::BufferInitDescriptor { label: Some(label), contents, usage };
            self.device.create_buffer_init(&descriptor)
        };
        let camera =
            buffer("camera", &frame.camera_bytes(width, height), wgpu::BufferUsages::UNIFORM);
        let boxes = buffer("boxes", &frame.box_bytes(), wgpu::BufferUsages::VERTEX);
        let bindings = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera.as_entire_binding() }],
        });
        let [r, g, b] = frame.background.map(f64::from);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("boxes"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.create_view(&Default::default()),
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
        let count = u32::try_from(frame.boxes.len()).unwrap_or(u32::MAX);
        if count > 0 {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.set_vertex_buffer(0, boxes.slice(..));
            pass.draw(0..VERTICES_PER_BOX, 0..count);
        }
    }

    fn create_texture(
        &self,
        format: wgpu::TextureFormat,
        extra_usage: wgpu::TextureUsages,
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
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
    }

    fn read(&self, buffer: &wgpu::Buffer) -> Result<Vec<u8>, RenderError> {
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            // The receiver only disappears when `read` has already returned an error.
            drop(sender.send(result));
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(gpu)?;
        receiver.recv().map_err(gpu)?.map_err(gpu)?;
        Ok(buffer.get_mapped_range(..).map_err(gpu)?.to_vec())
    }
}

fn gpu(error: impl fmt::Display) -> RenderError {
    RenderError::Gpu(error.to_string())
}

fn create_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("box.wgsl"));
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("boxes"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_PER_BOX,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
            })],
        },
        primitive: wgpu::PrimitiveState {
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        },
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
