use glam::Mat4;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// Numbers of a side of the squares that `pyramid.wgsl` computes together.
const GROUP: u32 = 8;

/// The depth of a picture, halved again and again.
pub(crate) struct Pyramid {
    /// All its levels.
    pub(crate) view: wgpu::TextureView,
    levels: Vec<wgpu::TextureView>,
    /// Pixels of the picture.
    pub(crate) size: (u32, u32),
    /// From the scene to the picture that it has, or nothing when it has none.
    pub(crate) matrix: Option<Mat4>,
}

/// Makes pyramids.
pub(crate) struct Builder {
    layout: wgpu::BindGroupLayout,
    from_depth: wgpu::ComputePipeline,
    from_wider: wgpu::ComputePipeline,
    /// Take the place of what each step does not read.
    no_depth: wgpu::TextureView,
    pub(crate) no_numbers: wgpu::TextureView,
}

impl Pyramid {
    pub(crate) fn new(device: &wgpu::Device, size: (u32, u32)) -> Self {
        // Powers of 2, so that each number of a level is exactly over four of the one below.
        let [width, height] = [size.0, size.1].map(|side| side.div_ceil(2).next_power_of_two());
        let levels = width.max(height).ilog2().saturating_add(1);
        let usage = wgpu::TextureUsages::STORAGE_BINDING;
        let texture = create(device, FORMAT, (width, height, levels), usage);
        let level = |base_mip_level| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let view = texture.create_view(&Default::default());
        Self { view, levels: (0..levels).map(level).collect(), size, matrix: None }
    }
}

impl Builder {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        let texture = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let kinds = [
            texture(wgpu::TextureSampleType::Depth),
            texture(wgpu::TextureSampleType::Float { filterable: false }),
            wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: FORMAT,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
        ];
        let entry = |(binding, ty)| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let label = Some("pyramid");
        let entries: Vec<_> = (0..).zip(kinds).map(entry).collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label,
            entries: &entries,
        });
        let shader = crate::log_made::module(device, wgpu::include_wgsl!("pyramid.wgsl"));
        let pipelines = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |name| {
            crate::log_made::compute(device, &wgpu::ComputePipelineDescriptor {
                label,
                layout: Some(&pipelines),
                module: &shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let nothing = |format| {
            let texture = create(device, format, (1, 1, 1), wgpu::TextureUsages::empty());
            texture.create_view(&Default::default())
        };
        Self {
            from_depth: pipeline("from_depth"),
            from_wider: pipeline("from_wider"),
            layout,
            no_depth: nothing(crate::painter::DEPTH),
            no_numbers: nothing(FORMAT),
        }
    }

    /// Fills `pyramid` with `depth`, which has its size.
    pub(crate) fn fill(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pyramid: &Pyramid,
        depth: &wgpu::TextureView,
    ) {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        let mut size =
            [pyramid.size.0, pyramid.size.1].map(|it| it.div_ceil(2).next_power_of_two());
        let mut wider = None;
        for level in &pyramid.levels {
            let views = [
                if wider.is_none() { depth } else { &self.no_depth },
                wider.unwrap_or(&self.no_numbers),
                level,
            ];
            let entry = |(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            };
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pyramid"),
                layout: &self.layout,
                entries: &(0..).zip(views).map(entry).collect::<Vec<_>>(),
            });
            let is_first = wider.is_none();
            pass.set_pipeline(if is_first { &self.from_depth } else { &self.from_wider });
            pass.set_bind_group(0, &group, &[]);
            let [across, down] = size.map(|side| side.div_ceil(GROUP));
            pass.dispatch_workgroups(across, down, 1);
            size = size.map(|side| (side / 2).max(1));
            wider = Some(level);
        }
    }
}

fn create(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    (width, height, mip_level_count): (u32, u32, u32),
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pyramid"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}
