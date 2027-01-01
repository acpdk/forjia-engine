use glam::{Quat, Vec3};

use crate::coats::{Bends, Loaded, NO_EYE, coat_bytes, create_coats, seconds_of, wind_of};
use crate::frame::eye_of;
use crate::painter::LIGHT;
use crate::sight::{Ball, Sight};
use crate::view::{Stage, Views};
use crate::{Frame, Item, PlacedCoat, PlacedGrid};

/// What goes after the shaders of all materials for one that fills things, whose surface is not drawn.
pub(crate) const SHADER: &str = concat!(
    include_str!("filled.wgsl"),
    "fn surface(at: At, plain: Surface) -> Surface {\n    return plain;\n}\n"
);
/// Corners of a box drawn as one strip.
const VERTICES: u32 = 14;
/// Cells of the light along the longest side of a box without a grid.
const CELLS: f32 = 24.0;
/// Most of them along any side.
const MOST_CELLS: u32 = 32;
/// Cells of a side of the groups that `filled.wgsl` computes together.
const GROUP: u32 = 4;

/// What the materials that fill things share.
pub(crate) struct Fills {
    /// Where the light is written.
    written: wgpu::BindGroupLayout,
    /// Where it is read, and the depth.
    read: wgpu::BindGroupLayout,
    light: wgpu::PipelineLayout,
    picture: wgpu::PipelineLayout,
}

/// What draws one material that fills things.
pub(crate) struct Filling {
    light: wgpu::ComputePipeline,
    picture: wgpu::RenderPipeline,
}

/// A thing filled with a material, ready to draw.
pub(crate) struct Filled<'a> {
    filling: &'a Filling,
    coats: wgpu::BindGroup,
    lights: wgpu::TextureView,
    /// Cells of the light.
    cells: [u32; 3],
}

impl Fills {
    /// `coats` is the group of a material of the game.
    pub(crate) fn new(device: &wgpu::Device, views: &Views, coats: &wgpu::BindGroupLayout) -> Self {
        let lights = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        };
        let depths = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let new_lights = wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: LIGHT,
            view_dimension: wgpu::TextureViewDimension::D3,
        };
        let group =
            |visibility, first: u32, types: &[wgpu::BindingType]| {
                let entries = (first..).zip(types).map(|(binding, ty)| {
                    wgpu::BindGroupLayoutEntry { binding, visibility, ty: *ty, count: None }
                });
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("filled"),
                    entries: &entries.collect::<Vec<_>>(),
                })
            };
        let read = group(wgpu::ShaderStages::FRAGMENT, 0, &[lights, depths]);
        let written = group(wgpu::ShaderStages::COMPUTE, 2, &[new_lights]);
        let layout = |own| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("filled"),
                bind_group_layouts: &[Some(&views.layout), Some(coats), Some(own)],
                immediate_size: 0,
            })
        };
        Self { light: layout(&written), picture: layout(&read), written, read }
    }

    pub(crate) fn prepare(&self, device: &wgpu::Device, module: &wgpu::ShaderModule) -> Filling {
        let light = crate::log_made::compute(device, &wgpu::ComputePipelineDescriptor {
            label: Some("light in a filled thing"),
            layout: Some(&self.light),
            module,
            entry_point: Some("light_filled"),
            compilation_options: Default::default(),
            cache: None,
        });
        // The shader compares the depth. With it, what is in front of a wall would be cut.
        let depth = Stage::Picture.depth(false).map(|it| wgpu::DepthStencilState {
            depth_compare: Some(wgpu::CompareFunction::Always),
            ..it
        });
        let picture = crate::log_made::render(device, &wgpu::RenderPipelineDescriptor {
            label: Some("filled"),
            layout: Some(&self.picture),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("vertex_filled"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                // The far sides of the box, which are seen from inside too.
                cull_mode: Some(wgpu::Face::Front),
                ..Default::default()
            },
            depth_stencil: depth,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some("fragment_filled"),
                compilation_options: Default::default(),
                targets: &Stage::Picture
                    .targets(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
            }),
            multiview_mask: None,
            cache: None,
        });
        Filling { light, picture }
    }

    /// Computes the light in all of them. `view` has the shadows.
    pub(crate) fn light(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::BindGroup,
        things: &[Filled<'_>],
    ) {
        if things.is_empty() {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_bind_group(0, view, &[]);
        for thing in things {
            pass.set_pipeline(&thing.filling.light);
            pass.set_bind_group(1, &thing.coats, &[]);
            let lights = wgpu::BindingResource::TextureView(&thing.lights);
            pass.set_bind_group(2, &bind(device, &self.written, &[(2, lights)]), &[]);
            let [width, height, depth] = thing.cells.map(|cells| cells.div_ceil(GROUP));
            pass.dispatch_workgroups(width, height, depth);
        }
    }

    /// Draws all of them, once they have their light. The first group of bindings is already there.
    /// `depth` is that of the pass, which does not write it.
    pub(crate) fn draw(
        &self,
        device: &wgpu::Device,
        pass: &mut wgpu::RenderPass<'_>,
        things: &[Filled<'_>],
        depth: &wgpu::TextureView,
    ) {
        for thing in things {
            let own = [&thing.lights, depth].map(wgpu::BindingResource::TextureView);
            let [lights, depth] = own;
            pass.set_pipeline(&thing.filling.picture);
            pass.set_bind_group(1, &thing.coats, &[]);
            pass.set_bind_group(2, &bind(device, &self.read, &[(0, lights), (1, depth)]), &[]);
            pass.draw(0..VERTICES, 0..1);
        }
    }
}

impl<'a> Filled<'a> {
    /// Those that `sight` sees, from far to near. `find` gives a material, and `bind` its group.
    pub(crate) fn all(
        device: &wgpu::Device,
        (frame, sight): (&Frame, &Sight),
        find: impl Fn(&PlacedCoat) -> Option<(&'a Loaded, &'a Filling)>,
        bind: impl Fn(&wgpu::Buffer, &'a Loaded, &PlacedCoat) -> wgpu::BindGroup,
    ) -> Vec<Self> {
        let seen = frame.fills.iter().filter(|it| sight.sees(Ball::around(&it.item)));
        let mut seen: Vec<_> = seen.map(|it| (frame.distance(it.item.position), it)).collect();
        seen.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        let prepare = |(_, placed): (f32, &PlacedCoat)| {
            let (loaded, filling) = find(placed)?;
            let bytes = coat_bytes(
                (&placed.coat, &placed.item),
                (&loaded.numbers, None),
                (seconds_of(frame), NO_EYE),
            );
            let coats = bind(
                &create_coats(device, (0, (0.0, Bends::WHOLE), wind_of(frame, 0.0)), &bytes),
                loaded,
                placed,
            );
            let cells = cells_of(&placed.item, placed.grid.as_ref());
            Some(Self { filling, coats, lights: create_lights(device, cells), cells })
        };
        seen.into_iter().filter_map(prepare).collect()
    }
}

/// Cells of the light in a box: those of its grid, whose middles are not inside walls, or about as wide
/// as high.
fn cells_of(item: &Item, grid: Option<&PlacedGrid>) -> [u32; 3] {
    if let Some(grid) = grid.filter(|it| it.size != [1; 3]) {
        // Each one takes the place of a whole number of those of a grid with more.
        return grid.size.map(|side| {
            let together = side.div_ceil(MOST_CELLS).max(1);
            side.div_ceil(together).max(1)
        });
    }
    let longest = item.size.into_iter().fold(0.001, f32::max);
    item.size.map(|side| (side / longest * CELLS).ceil().clamp(1.0, CELLS) as u32)
}

fn create_lights(
    device: &wgpu::Device,
    [width, height, depth_or_array_layers]: [u32; 3],
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("light in a filled thing"),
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

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: &[(u32, wgpu::BindingResource<'_>)],
) -> wgpu::BindGroup {
    let entries = resources.iter().cloned();
    let entries = entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("filled"),
        layout,
        entries: &entries.collect::<Vec<_>>(),
    })
}

/// Whether something that a material fills may be between the camera and a point.
pub(crate) fn may_hide(frame: &Frame, point: Vec3) -> bool {
    let [x, y, z, is_place] = eye_of(&frame.camera);
    let eye = Vec3::new(x, y, z);
    // Without perspective it is a direction.
    let way = if is_place > 0.0 { eye - point } else { eye * forja_schema::FAR_METRES };
    frame.fills.iter().any(|it| {
        let into_box = Quat::from_array(it.item.rotation).inverse();
        let from = into_box * (point - Vec3::from(it.item.position));
        crosses(from, into_box * way, Vec3::from(it.item.size) / 2.0)
    })
}

/// Whether the line that goes `way` from a point touches a box around 0, whose corners are at
/// `half`.
pub(crate) fn crosses(from: Vec3, way: Vec3, half: Vec3) -> bool {
    let (one, other) = ((-half - from) / way, (half - from) / way);
    let start = one.min(other).max_element().max(0.0);
    let end = one.max(other).min_element().min(1.0);
    start <= end
}
