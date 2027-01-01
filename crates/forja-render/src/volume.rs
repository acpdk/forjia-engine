use crate::device::Device;
use crate::painter::LIGHT;
use crate::view::{Stage, Views};

/// Cells across, down and away from the camera.
const CELLS: (u32, u32, u32) = (128, 72, 48);
/// Cells of a side of the squares that `volume.wgsl` computes together.
const GROUP: u32 = 8;

/// Computes the light in the fog.
pub(crate) struct Volume {
    pipeline: wgpu::ComputePipeline,
}

impl Volume {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volume"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::StorageTexture {
                    access: wgpu::StorageTextureAccess::WriteOnly,
                    format: LIGHT,
                    view_dimension: wgpu::TextureViewDimension::D3,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("volume"),
            bind_group_layouts: &[Some(&views.layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = crate::log_made::compute(device, &wgpu::ComputePipelineDescriptor {
            label: Some("volume"),
            layout: Some(&layout),
            module: &Stage::compile(device, "volume", include_str!("volume.wgsl")),
            entry_point: None,
            compilation_options: Default::default(),
            cache: None,
        });
        Self { pipeline }
    }

    /// Fills `cells` with the light that `view` has, once its shadows are drawn.
    pub(crate) fn light(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        cells: &wgpu::TextureView,
    ) {
        let cells = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("volume"),
            layout: &self.pipeline.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(cells),
            }],
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(1, &cells, &[]);
        let (width, height, _) = CELLS;
        pass.dispatch_workgroups(width.div_ceil(GROUP), height.div_ceil(GROUP), 1);
    }
}

/// Where the light of the fog is kept.
pub(crate) fn create_cells(device: &wgpu::Device, is_empty: bool) -> wgpu::TextureView {
    let (width, height, depth_or_array_layers) = if is_empty { (1, 1, 1) } else { CELLS };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("volume"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: LIGHT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
