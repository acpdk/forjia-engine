use std::cell::{OnceCell, RefCell};

use half::f16;
use half::slice::HalfFloatSliceExt;

use crate::PlacedGrid;
use crate::coats::STAGES;

/// Where `grid.wgsl` finds the cells, after the images.
pub(crate) const BINDING: u32 = 5;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub(crate) fn layout() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: BINDING,
        visibility: STAGES,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        },
        count: None,
    }
}

/// The grids in the graphics card. A game may change one in each picture, and a new texture each time
/// makes some pictures late, so those of the last picture are written again.
#[derive(Default)]
pub(crate) struct Grids {
    /// For what has no grid.
    empty: OnceCell<wgpu::TextureView>,
    /// Those of the last picture that this one has not taken yet.
    free: RefCell<Vec<Kept>>,
    used: RefCell<Vec<Kept>>,
}

struct Kept {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Grids {
    /// To call once for each picture, after the one before was given to the graphics card.
    pub(crate) fn begin(&self) {
        self.free.replace(self.used.take());
    }

    /// Puts a grid in the graphics card. Without one, or if it is too large, there is a cell of 0.
    pub(crate) fn upload(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        grid: Option<&PlacedGrid>,
    ) -> wgpu::TextureView {
        let most = device.limits().max_texture_dimension_3d;
        let Some(grid) = grid.filter(|it| it.size.iter().all(|side| (1..=most).contains(side)))
        else {
            let empty = || {
                let Kept { texture, view } = create(device, [1; 3]);
                write(queue, &texture, &[]);
                view
            };
            return self.empty.get_or_init(empty).clone();
        };
        let [width, height, depth_or_array_layers] = grid.size;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers };
        let mut free = self.free.borrow_mut();
        let found = free.iter().position(|it| it.texture.size() == size);
        let kept = found.map_or_else(|| create(device, grid.size), |at| free.swap_remove(at));
        write(queue, &kept.texture, &grid.cells);
        let view = kept.view.clone();
        self.used.borrow_mut().push(kept);
        view
    }
}

fn create(device: &wgpu::Device, [width, height, depth_or_array_layers]: [u32; 3]) -> Kept {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("grid"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&Default::default());
    Kept { texture, view }
}

/// Changes every cell. Those that are missing are 0.
fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, cells: &[[f32; 4]]) {
    let size = texture.size();
    let sides = [size.width, size.height, size.depth_or_array_layers];
    let count = sides.into_iter().map(|it| it as usize).fold(4, usize::saturating_mul);
    let numbers = cells.as_flattened();
    let numbers = numbers.get(..count).unwrap_or(numbers);
    // All at once, because one by one each would ask the processor what it can do.
    let mut halves = vec![f16::ZERO; count];
    if let Some(halves) = halves.get_mut(..numbers.len()) {
        halves.convert_from_f32_slice(numbers);
    }
    let bytes: Vec<u8> = halves.iter().flat_map(|it| it.to_le_bytes()).collect();
    let layout = wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: FORMAT.block_copy_size(None).and_then(|it| it.checked_mul(size.width)),
        rows_per_image: Some(size.height),
    };
    queue.write_texture(texture.as_image_copy(), &bytes, layout, size);
}

/// To know whether a grid is another one.
pub(crate) fn mark(grid: &PlacedGrid) -> Vec<u8> {
    grid.cells.as_flattened().iter().flat_map(|it| it.to_le_bytes()).collect()
}
