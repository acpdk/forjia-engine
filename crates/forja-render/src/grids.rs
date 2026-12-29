use half::f16;
use wgpu::util::DeviceExt;

use crate::PlacedGrid;

/// Where `grid.wgsl` finds the cells, after the images.
pub(crate) const BINDING: u32 = 5;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub(crate) fn layout() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: BINDING,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    }
}

/// Puts a grid in the graphics card. Without one, or if it is too large, there is a cell of 0.
pub(crate) fn upload(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    grid: Option<&PlacedGrid>,
) -> wgpu::TextureView {
    let most = device.limits().max_texture_dimension_3d;
    let grid = grid.filter(|it| it.size.iter().all(|side| (1..=most).contains(side)));
    let [width, height, depth_or_array_layers] = grid.map_or([1; 3], |it| it.size);
    let size = wgpu::Extent3d { width, height, depth_or_array_layers };
    let count = [width, height, depth_or_array_layers].into_iter().map(|it| it as usize);
    let count = count.fold(1, usize::saturating_mul);
    let cells = grid.into_iter().flat_map(|it| &it.cells).copied();
    let cells = cells.chain(std::iter::repeat([0.0; 4])).take(count);
    let bytes = cells.flatten().flat_map(|it| f16::from_f32(it).to_le_bytes());
    let texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("grid"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &bytes.collect::<Vec<u8>>(),
    );
    texture.create_view(&Default::default())
}

/// To know whether a grid is another one.
pub(crate) fn mark(grid: &PlacedGrid) -> Vec<u8> {
    grid.cells.iter().flatten().flat_map(|it| it.to_le_bytes()).collect()
}
