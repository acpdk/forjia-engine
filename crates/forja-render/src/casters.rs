//! What is highest and lowest around each place of the maps of the sun.

use crate::shadows::SIDE;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba32Float;
/// Pixels of the maps that each number says of, to a side.
pub(crate) const BLOCK: u32 = 8;
/// Numbers of a side of the squares that `casters.wgsl` computes together.
const GROUP: u32 = 8;

/// Fills the texture that `create` makes.
pub(crate) struct Casters {
    steps: [(wgpu::ComputePipeline, wgpu::BindGroup); 2],
}

impl Casters {
    /// Reads `maps` with `sampler` and writes in `target`.
    pub(crate) fn new(
        device: &wgpu::Device,
        maps: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        target: &wgpu::TextureView,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("casters.wgsl"));
        let blocks = create(device, sides());
        let step = |name, bindings: &[(u32, wgpu::BindingResource<'_>)]| {
            let label = Some("casters");
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label,
                layout: None,
                module: &shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            });
            let entries: Vec<_> = bindings
                .iter()
                .map(|(binding, resource)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: resource.clone(),
                })
                .collect();
            let layout = &pipeline.get_bind_group_layout(0);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label,
                layout,
                entries: &entries,
            });
            (pipeline, group)
        };
        let view = wgpu::BindingResource::TextureView;
        let sampler = wgpu::BindingResource::Sampler(sampler);
        let steps = [
            step("of_blocks", &[(0, view(maps)), (1, sampler), (3, view(&blocks))]),
            step("of_neighbours", &[(2, view(&blocks)), (3, view(target))]),
        ];
        Self { steps }
    }

    pub(crate) fn fill(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        let groups = sides().div_ceil(GROUP);
        for (pipeline, group) in &self.steps {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(groups, groups, 1);
        }
    }
}

/// Numbers of a side of all the maps, which are two by two.
pub(crate) fn sides() -> u32 {
    SIDE.saturating_mul(2) / BLOCK
}

pub(crate) fn create(device: &wgpu::Device, side: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("casters"),
        size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    texture.create_view(&Default::default())
}
