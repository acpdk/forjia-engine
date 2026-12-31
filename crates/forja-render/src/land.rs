//! The ground drawn straight from its heights: a square grid in many places, with squares that double
//! their side as they go away from the camera. It is the CDLOD of Filip Strugar.
// A ground has at most 4,097 heights a side, so the numbers of its nodes are always small.
#![allow(clippy::arithmetic_side_effects)]

use std::collections::BTreeMap;

use forja_schema::Heights;
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::coat_images::CoatImages;
use crate::frame::to_bytes;
use crate::sight::{Ball, Eye, Sight};
use crate::view::{LatePipeline, Stage, Views};
use crate::{MaterialArt, coats};

/// Squares of a side of a node, as in `land.wgsl`.
const SIDE: u32 = 32;
/// Pixels of a square where its level ends.
const PIXELS: f32 = 6.0;
/// Squares that a level reaches at least. With less, two levels would change in the same place.
const NEAREST: f32 = 132.0;
/// Bytes of a node: those of a place, and `Node` of the shader.
const NODE_BYTES: u64 = 100;

/// What draws the ground, with a material of the game or without one.
pub(crate) type Pipelines = BTreeMap<Stage, LatePipeline>;

/// Draws every ground.
pub(crate) struct Lands {
    layout: wgpu::BindGroupLayout,
    pipelines: Pipelines,
    /// The same with the numbers and images of a material of the game.
    coats_layout: wgpu::BindGroupLayout,
    layout_with_coats: wgpu::PipelineLayout,
    indices: wgpu::Buffer,
}

/// A ground in the graphics card.
pub(crate) struct Land {
    material: wgpu::BindGroup,
    /// The heights and what says how many there are.
    buffers: [wgpu::Buffer; 2],
    group: wgpu::BindGroup,
    count: [u32; 2],
    size: Vec3,
    /// The lowest and highest height of each node, from the smallest nodes to a single one.
    levels: Vec<Level>,
}

struct Level {
    columns: u32,
    heights: Vec<[f32; 2]>,
}

/// The nodes of a picture.
pub(crate) struct Nodes {
    buffer: wgpu::Buffer,
    balls: Vec<Ball>,
}

impl Lands {
    pub(crate) fn new(
        device: &wgpu::Device,
        views: &Views,
        materials: &wgpu::BindGroupLayout,
    ) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let list = wgpu::BufferBindingType::Storage { read_only: true };
        let own = [entry(0, list), entry(1, wgpu::BufferBindingType::Uniform)];
        let images = CoatImages::layout(coats::BINDING_OF_MODELS + 1);
        let numbers = entry(coats::BINDING_OF_MODELS, list);
        let with_coats: Vec<_> = own.into_iter().chain([numbers]).chain(images).collect();
        let [layout, coats_layout] = [&own[..], &with_coats].map(|entries| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("land"),
                entries,
            })
        });
        let [for_draw, layout_with_coats] = [&layout, &coats_layout].map(|own| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("land"),
                bind_group_layouts: &[&views.layout, materials, own].map(Some),
                immediate_size: 0,
            })
        });
        let source = concat!(
            include_str!("moved.wgsl"),
            include_str!("place.wgsl"),
            include_str!("sheen.wgsl"),
            include_str!("surface.wgsl"),
            include_str!("model.wgsl"),
            include_str!("land.wgsl"),
            include_str!("land_plain.wgsl")
        );
        let shader = Stage::compile(device, "land", source);
        let line = SIDE + 1;
        let squares = (0..SIDE).flat_map(|row| (0..SIDE).map(move |column| row * line + column));
        let indices =
            squares.flat_map(|it| [it, it + line, it + 1, it + line, it + line + 1, it + 1]);
        let indices: Vec<u8> = indices.flat_map(|it| (it as u16).to_le_bytes()).collect();
        Self {
            pipelines: pipelines_of(device, &for_draw, &shader),
            coats_layout,
            layout_with_coats,
            indices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("land"),
                contents: &indices,
                usage: wgpu::BufferUsages::INDEX,
            }),
            layout,
        }
    }

    /// What draws the ground with a material of the game.
    /// Those of every picture are made now for the stages in `used`.
    pub(crate) fn pipelines_with(
        &self,
        device: &wgpu::Device,
        coat: &MaterialArt,
        used: Option<&[Stage]>,
    ) -> Pipelines {
        let source = coat.shader_of_lands();
        let shader = Stage::compile_whole(device, "material of the game", source);
        let pipelines = pipelines_of(device, &self.layout_with_coats, &shader);
        if let Some(used) = used {
            let common = used.iter().chain(&[Stage::Depth, Stage::Shadows]);
            for pipeline in common.filter_map(|it| pipelines.get(it)) {
                LatePipeline::force(pipeline);
            }
        }
        pipelines
    }

    /// The numbers of a material in `coats`, and its images, for `land`.
    pub(crate) fn bind_coat(
        &self,
        device: &wgpu::Device,
        land: &Land,
        (coats, images): (&wgpu::Buffer, &CoatImages),
    ) -> wgpu::BindGroup {
        let [heights, numbers] = &land.buffers;
        let buffers = [heights, numbers, coats].map(|it| it.as_entire_binding());
        coats::bind(device, &self.coats_layout, buffers.into_iter().chain(images.resources()))
    }

    pub(crate) fn load(
        &self,
        device: &wgpu::Device,
        heights: &Heights,
        size: Vec3,
        material: wgpu::BindGroup,
    ) -> Land {
        let count = [heights.columns as u32, heights.rows() as u32];
        let mut bytes: Vec<u8> = heights.values.iter().flat_map(|it| it.to_le_bytes()).collect();
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        let mut numbers = to_bytes(&[size.x, size.y, size.z, 0.0]);
        numbers.extend([count[0], count[1], 0, 0].iter().flat_map(|it| it.to_le_bytes()));
        let buffer = |contents: &[u8], usage| {
            let label = Some("land");
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        };
        let heights_buffer = buffer(&bytes, wgpu::BufferUsages::STORAGE);
        let numbers = buffer(&numbers, wgpu::BufferUsages::UNIFORM);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("land"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: heights_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: numbers.as_entire_binding() },
            ],
        });
        let buffers = [heights_buffer, numbers];
        Land { material, buffers, group, count, size, levels: levels_of(heights, size.y) }
    }

    /// Draws the nodes in `sight`. The first group of bindings is already there.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        (land, nodes, coat): (&Land, &Nodes, Option<(&Pipelines, &wgpu::BindGroup)>),
        sight: &Sight,
    ) {
        let (pipelines, group) = coat.unwrap_or((&self.pipelines, &land.group));
        let Some(pipeline) = pipelines.get(&stage) else { return };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, &land.material, &[]);
        pass.set_bind_group(2, group, &[]);
        pass.set_vertex_buffer(0, nodes.buffer.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint16);
        let seen: Vec<bool> = nodes.balls.iter().map(|ball| sight.sees(*ball)).collect();
        let mut start = 0_u32;
        for together in seen.chunk_by(|a, b| a == b) {
            let end = start + together.len() as u32;
            if together.first() == Some(&true) {
                pass.draw_indexed(0..SIDE * SIDE * 6, 0, start..end);
            }
            start = end;
        }
    }
}

impl Land {
    /// What `eye` needs of the ground in the place with a `number`, whose bytes are `row`. It is the same wherever it
    /// looks, so that the shadows fit.
    pub(crate) fn nodes(
        &self,
        device: &wgpu::Device,
        eye: Eye,
        (number, place, row): (u32, Mat4, &[u8]),
    ) -> Nodes {
        let scale = place.x_axis.truncate().length();
        let square = self.size.x / (self.count[0].max(2) - 1) as f32 * scale;
        let top = place.transform_point3(Vec3::Y * self.size.y / 2.0).y;
        let above = (eye.position.y - top).max(0.0);
        let reach = if eye.has_perspective { eye.pixels / PIXELS } else { NEAREST };
        let reach = reach.max(NEAREST) * square;
        let mut found = Found { place, eye: eye.position, above, reach, nodes: Vec::new() };
        let last = self.levels.len().saturating_sub(1);
        self.choose(last, [0, 0], &mut found);
        let mut bytes = Vec::with_capacity(found.nodes.len() * NODE_BYTES as usize);
        for (at, level, _) in &found.nodes {
            // Nothing comes after the last level.
            let ends = if *level == last { f32::MAX } else { reach * (1_u32 << level) as f32 };
            bytes.extend(row);
            bytes.extend(
                [at[0], at[1], *level as u32, number].iter().flat_map(|it| it.to_le_bytes()),
            );
            bytes.extend(to_bytes(&[eye.position.x, eye.position.z, above * above, ends]));
        }
        Nodes {
            buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("land"),
                contents: &bytes,
                usage: wgpu::BufferUsages::VERTEX,
            }),
            balls: found.nodes.into_iter().map(|(_, _, ball)| ball).collect(),
        }
    }

    fn choose(&self, level: usize, node: [u32; 2], found: &mut Found) {
        let Some(of_level) = self.levels.get(level) else { return };
        let side = SIDE << level;
        let [column, row] = node.map(|it| it * side);
        let [columns, rows] = self.count.map(|it| it - 1);
        if column >= columns || row >= rows {
            return;
        }
        let index = (node[1] * of_level.columns + node[0]) as usize;
        let [low, high] = of_level.heights.get(index).copied().unwrap_or_default();
        let share = |at: u32, count: u32| at.min(count) as f32 / count as f32 - 0.5;
        let low =
            Vec3::new(share(column, columns) * self.size.x, low, share(row, rows) * self.size.z);
        let high = Vec3::new(
            share(column + side, columns) * self.size.x,
            high,
            share(row + side, rows) * self.size.z,
        );
        let corners = [0, 1, 2, 3, 4, 5, 6, 7].map(|it| {
            let pick = |bit: u32, low, high| if it & bit != 0 { high } else { low };
            let corner =
                Vec3::new(pick(1, low.x, high.x), pick(2, low.y, high.y), pick(4, low.z, high.z));
            found.place.transform_point3(corner)
        });
        if level > 0 {
            let ball = Ball::of(&corners);
            let nearest = corners.iter().copied().fold(Vec3::INFINITY, Vec3::min);
            let farthest = corners.iter().copied().fold(Vec3::NEG_INFINITY, Vec3::max);
            let far = found.eye - found.eye.clamp(nearest, farthest);
            let away = (far.x * far.x + far.z * far.z + found.above * found.above).sqrt();
            // The level before does not reach here.
            if away >= found.reach * (1_u32 << (level - 1)) as f32 {
                found.nodes.push(([column, row], level, ball));
                return;
            }
            for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                self.choose(level - 1, [node[0] * 2 + x, node[1] * 2 + z], found);
            }
            return;
        }
        found.nodes.push(([column, row], level, Ball::of(&corners)));
    }
}

struct Found {
    place: Mat4,
    eye: Vec3,
    above: f32,
    reach: f32,
    nodes: Vec<([u32; 2], usize, Ball)>,
}

fn levels_of(heights: &Heights, tall: f32) -> Vec<Level> {
    let (squares, rows) = (heights.columns - 1, heights.rows() - 1);
    let side = SIDE as usize;
    let columns = squares.div_ceil(side);
    let nodes = (0..rows.div_ceil(side)).flat_map(|row| (0..columns).map(move |it| (it, row)));
    let first = nodes.map(|(column, row)| {
        let mut found = [f32::INFINITY, f32::NEG_INFINITY];
        for row in row * side..=((row + 1) * side).min(rows) {
            for column in column * side..=((column + 1) * side).min(squares) {
                let height = heights.at(row, column) * tall;
                found = [found[0].min(height), found[1].max(height)];
            }
        }
        found
    });
    let mut levels = vec![Level { columns: columns as u32, heights: first.collect() }];
    while let Some(last) = levels.last().filter(|it| it.heights.len() > 1) {
        let (wide, high) = (last.columns, last.heights.len() as u32 / last.columns);
        let columns = wide.div_ceil(2);
        let nodes = (0..high.div_ceil(2)).flat_map(|row| (0..columns).map(move |it| (it, row)));
        let joined = nodes.map(|(column, row)| {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, z)| {
                let (column, row) = (column * 2 + x, row * 2 + z);
                let is_there = column < wide && row < high;
                is_there
                    .then(|| last.heights.get((row * wide + column) as usize).copied())
                    .flatten()
            });
            four.into_iter().flatten().fold([f32::INFINITY, f32::NEG_INFINITY], |all, it| {
                [all[0].min(it[0]), all[1].max(it[1])]
            })
        });
        let heights = joined.collect();
        levels.push(Level { columns, heights });
    }
    levels
}

fn pipelines_of(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> Pipelines {
    let stages = Stage::ALL.into_iter().filter(|it| *it != Stage::Moved);
    let pipelines = stages.map(|stage| {
        let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
        let create = move || create_pipeline(&device, &layout, &shader, stage);
        (stage, LatePipeline::new(Box::new(create)))
    });
    pipelines.collect()
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
) -> wgpu::RenderPipeline {
    let attributes = wgpu::vertex_attr_array![
        4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Uint32,
        9 => Uint32x4, 10 => Float32x4];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("land"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("land_vertex"),
            compilation_options: stage.options(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: NODE_BYTES,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
        },
        primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
        depth_stencil: stage.depth(true),
        multisample: stage.multisample(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: stage.options(),
            targets: &stage.targets(None),
        }),
        multiview_mask: None,
        cache: None,
    })
}
