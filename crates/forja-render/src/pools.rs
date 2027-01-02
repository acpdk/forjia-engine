//! What flows or piles up in the pools. The points of each one are spread in textures as soft spots
//! that join, and then a surface is drawn where they are thick enough.
#![allow(clippy::arithmetic_side_effects)]

use forja_schema::Substance;
use glam::{Mat4, Vec3};
use half::f16;
use wgpu::util::DeviceExt;

use crate::Frame;
use crate::device::Device;
use crate::frame::{PlacedPool, to_bytes};
use crate::late::{LatePipeline, Shader};
use crate::painter::{DEPTH, LIGHT, begin_again};
use crate::sprite_sheets::create_layout;
use crate::view::{Stage, Views};
use crate::water::{copy, create_like, uniform};

/// Fewest and most pixels of a side of a cell in the textures of a pool. More are not seen, because the
/// spots are soft.
const PIXELS: [f32; 2] = [3.0, 8.0];
/// Numbers of each point and of each substance.
const POINT: usize = 5;
const SUBSTANCE: usize = 12;
/// As in `pool.wgsl`.
const MOST_SUBSTANCES: usize = 32;
/// Times that the light that substances give is spread to the cells beside them.
const SPREADS: usize = 6;

/// Draws the pools.
pub(crate) struct PoolPainter {
    spots: wgpu::RenderPipeline,
    nearest: wgpu::RenderPipeline,
    surfaces: [LatePipeline; 3],
    of_spots: wgpu::BindGroupLayout,
    of_surface: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl PoolPainter {
    pub(crate) fn new(device: &Device, views: &Views) -> Self {
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let image = |filterable| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let sampler = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let of_spots = create_layout(device, "spots", &[numbers]);
        let (soft, exact) = (image(true), image(false));
        let of_surface =
            create_layout(device, "pool", &[numbers, soft, soft, exact, soft, soft, soft, sampler]);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("spots"),
            source: wgpu::ShaderSource::Wgsl(include_str!("pool_spots.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("spots"),
            bind_group_layouts: &[Some(&of_spots)],
            immediate_size: 0,
        });
        let sum = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let sum = Some(wgpu::BlendState { color: sum, alpha: sum });
        let create = |entry_point, count, blend| {
            let write_mask = wgpu::ColorWrites::ALL;
            let target = Some(wgpu::ColorTargetState { format: LIGHT, blend, write_mask });
            let depth_stencil = (count == 1).then(|| wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("spots"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<[f32; POINT]>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &vec![target; count],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let late = |stage: Stage| {
            let shader = Shader::new(device, "pool", Stage::source(include_str!("pool.wgsl")));
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("pool"),
                bind_group_layouts: &[Some(&views.layout), Some(&of_surface)],
                immediate_size: 0,
            });
            let device = device.clone();
            LatePipeline::new(&shader, move |shader| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("pool"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: shader,
                        entry_point: Some("vertex"),
                        compilation_options: stage.options(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleStrip,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(wgpu::CompareFunction::Less),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: shader,
                        entry_point: Some("fragment"),
                        compilation_options: stage.options(),
                        targets: &stage
                            .targets(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)),
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
        };
        Self {
            spots: create("spot", 2, sum),
            nearest: create("nearest", 1, None),
            surfaces: [Stage::Picture, Stage::Around, Stage::Flat].map(late),
            of_spots,
            of_surface,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("pool"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }

    /// Draws every pool of `frame`, from far to near, over `light`, behind what is nearer in `depth`.
    pub(crate) fn draw(
        &self,
        (device, queue): (&Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        (view, matrix, stage): (&wgpu::BindGroup, Mat4, Stage),
        frame: &Frame,
        (light, depth): (&wgpu::TextureView, &wgpu::TextureView),
    ) {
        let mut pools: Vec<&PlacedPool> =
            frame.pools.iter().filter(|it| !it.points.is_empty()).collect();
        pools.sort_by(|one, other| {
            let away = |it: &PlacedPool| frame.distance(it.item.position);
            away(other).total_cmp(&away(one))
        });
        let behind = create_like(device, light);
        for pool in pools {
            let [columns, rows] = pool.cells;
            // How many pixels of the picture a cell measures.
            let seen = |at: Vec3| {
                let at = matrix.project_point3(at);
                at.y * light.texture().height() as f32 / 2.0
            };
            let middle = Vec3::from(pool.item.position);
            let pixels = (seen(middle + Vec3::Y * pool.cell) - seen(middle)).abs();
            let pixels = if pixels.is_finite() { pixels } else { PIXELS[1] };
            let largest =
                device.limits().max_texture_dimension_2d as usize / columns.max(rows).max(1);
            let pixels = pixels.ceil().clamp(PIXELS[0], PIXELS[1]).min(largest as f32);
            let size = [columns as f32 * pixels, rows as f32 * pixels].map(|it| it as u32);
            let target = |format| {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("spots"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                texture.create_view(&Default::default())
            };
            let [colors, extras, nearest] = [LIGHT; 3].map(target);
            let distances = target(DEPTH);
            let numbers =
                uniform(device, &numbers_of(pool, frame.tick as f32 * frame.tick_seconds));
            let points: Vec<f32> = pool.points.as_flattened().to_vec();
            let points = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("spots"),
                contents: &to_bytes(&points),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let count = u32::try_from(pool.points.len()).unwrap_or(u32::MAX);
            let of_spots = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("spots"),
                layout: &self.of_spots,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: numbers.as_entire_binding(),
                }],
            });
            let cleared = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let passes: [(&[_], _, _); 2] = [
                (&[cleared(&colors), cleared(&extras)], None, &self.spots),
                (&[cleared(&nearest)], Some(&distances), &self.nearest),
            ];
            for (color_attachments, depth, pipeline) in passes {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("spots"),
                    color_attachments,
                    depth_stencil_attachment: depth.map(|view| {
                        wgpu::RenderPassDepthStencilAttachment {
                            view,
                            depth_ops: Some(wgpu::Operations {
                                load: wgpu::LoadOp::Clear(1.0),
                                store: wgpu::StoreOp::Discard,
                            }),
                            stencil_ops: None,
                        }
                    }),
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &of_spots, &[]);
                pass.set_vertex_buffer(0, points.slice(..));
                pass.draw(0..4, 0..count);
            }
            let inside = light_inside(pool);
            let inside = upload(device, queue, pool, &inside);
            let walls: Vec<[f32; 4]> = pool.walls.iter().map(|far| [*far, 0.0, 0.0, 0.0]).collect();
            let walls = upload(device, queue, pool, &walls);
            copy(encoder, light, &behind);
            let views = [&colors, &extras, &nearest, &inside, &walls, &behind];
            let mut resources = vec![numbers.as_entire_binding()];
            resources.extend(views.into_iter().map(wgpu::BindingResource::TextureView));
            resources.push(wgpu::BindingResource::Sampler(&self.sampler));
            let entries = (0..).zip(resources);
            let entries =
                entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
            let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pool"),
                layout: &self.of_surface,
                entries: &entries.collect::<Vec<_>>(),
            });
            let mut pass = begin_again(encoder, light, depth);
            let [picture, around, flat] = &self.surfaces;
            pass.set_pipeline(match stage {
                Stage::Around => around,
                Stage::Flat => flat,
                _ => picture,
            });
            pass.set_bind_group(0, view, &[]);
            pass.set_bind_group(1, &bindings, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

/// `Pool` in the shaders.
fn numbers_of(pool: &PlacedPool, seconds: f32) -> Vec<f32> {
    let [x, y, z] = pool.item.position;
    let [columns, rows] = pool.cells.map(|it| it as f32);
    let mut numbers = vec![x, y, z, pool.cell, columns, rows, seconds, 0.0];
    let substances = pool.substances.values().flat_map(|it| {
        let Substance { color: [red, green, blue], clarity, grain, shine, light, foam, .. } = it;
        [*red, *green, *blue, *clarity, *grain, *shine, *light, *foam, it.friction, 0.0, 0.0, 0.0]
    });
    numbers.extend(substances);
    numbers.resize(8 + SUBSTANCE * MOST_SUBSTANCES, 0.0);
    numbers
}

/// For each cell of a pool, how much of the light from above reaches it, and the light that the
/// substances around it give. The rows go from the top, with one more cell on each side.
fn light_inside(pool: &PlacedPool) -> Vec<[f32; 4]> {
    let [columns, rows] = pool.cells;
    let (stride, lines) = (columns + 2, rows + 2);
    let mut full = vec![[0.0_f32; 4]; stride * lines];
    let looks: Vec<&Substance> = pool.substances.values().collect();
    for [x, y, kind, ..] in &pool.points {
        let Some(look) = looks.get(*kind as usize) else { continue };
        let line = rows as f32 + 1.0 - y / pool.cell;
        let index = line as usize * stride + (x / pool.cell + 1.0) as usize;
        if let Some([hides, red, green, blue]) = full.get_mut(index) {
            // A quarter of a cell. What hides everything is dark a few cells deep.
            *hides += 0.25 / (look.clarity / pool.cell).max(5.0);
            *red += look.color[0] * look.light * 0.25;
            *green += look.color[1] * look.light * 0.25;
            *blue += look.color[2] * look.light * 0.25;
        }
    }
    let at = |all: &[[f32; 4]], index: usize| all.get(index).copied().unwrap_or_default();
    let mut light = vec![1.0_f32; stride * lines];
    for line in 1..lines {
        for column in 0..stride {
            let above = (line - 1) * stride + column;
            let get = |index: usize| light.get(index).copied().unwrap_or(1.0);
            let left = if column == 0 { above } else { above - 1 };
            let right = if column + 1 == stride { above } else { above + 1 };
            let from = get(above) * 0.5 + (get(left) + get(right)) * 0.25;
            let index = above + stride;
            let [hides, ..] = at(&full, index);
            if let Some(it) = light.get_mut(index) {
                *it = from / (1.0 + hides.min(1.0));
            }
        }
    }
    // Along each line and then along each column, some times.
    let mut given: Vec<[f32; 4]> = full;
    if looks.iter().any(|it| it.light > 0.0) {
        for _ in 0..SPREADS {
            for step in [1, stride] {
                let old = given.clone();
                for (index, it) in given.iter_mut().enumerate() {
                    let (one, two) = (at(&old, index.wrapping_sub(step)), at(&old, index + step));
                    for (part, it) in it.iter_mut().enumerate() {
                        let get = |all: &[f32; 4]| all.get(part).copied().unwrap_or_default();
                        *it = *it * 0.5 + (get(&one) + get(&two)) * 0.25;
                    }
                }
            }
        }
    }
    light
        .into_iter()
        .zip(given)
        .map(|(sky, [_, red, green, blue])| [red, green, blue, sky])
        .collect()
}

/// Four numbers for each cell of a pool, and one more cell on each side.
fn upload(
    device: &Device,
    queue: &wgpu::Queue,
    pool: &PlacedPool,
    numbers: &[[f32; 4]],
) -> wgpu::TextureView {
    let [width, height] = pool.cells.map(|it| u32::try_from(it + 2).unwrap_or(1));
    let numbers = numbers.iter().flatten().map(|it| f16::from_f32(*it).to_le_bytes());
    let mut bytes: Vec<u8> = numbers.flatten().collect();
    bytes.resize(width as usize * height as usize * 8, 0);
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("cells of a pool"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: LIGHT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let bytes_per_row = Some(width * 8);
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), &bytes, layout, size);
    texture.create_view(&Default::default())
}
