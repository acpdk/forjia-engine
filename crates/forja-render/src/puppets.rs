use std::collections::BTreeMap;
use std::ops::Range;

use forja_puppets::{Corner, Mesh, Skeleton, Stand};
use forja_schema::{Puppet, Sheet};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::grid::Grid;
use crate::past::Past;
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::sprites::Sprites;
use crate::view::{LatePipeline, Stage, Views};
use crate::{Art, Frame, Item, PlacedPuppet};

/// Numbers of each corner in the graphics card.
const NUMBERS: usize = 19;
const BYTES_PER_CORNER: u64 = size_of::<[f32; NUMBERS]>() as u64;
const BYTES_PER_PLACE: u64 = size_of::<[f32; 3]>() as u64;
/// Mixed with the number of an entity, whose hair may also remember its points.
const OF_PUPPET: u64 = 0x9e37_79b9_7f4a_7c15;

/// Draws the drawn characters with bones that were loaded before.
#[derive(Default)]
pub(crate) struct Puppets {
    loaded: BTreeMap<String, Loaded>,
    /// Made when a level first has puppets.
    pipelines: BTreeMap<Stage, LatePipeline>,
}

struct Loaded {
    skeleton: Skeleton,
    sheet: String,
    /// From the one behind to the one in front, each with its colour.
    parts: Vec<(Mesh, Vec3)>,
}

/// The puppets of one picture, ready to draw.
#[derive(Default)]
pub(crate) struct Prepared<'a> {
    /// The corners, their triangles, and where the corners were in the last picture.
    buffers: Option<[wgpu::Buffer; 3]>,
    pub(crate) things: Places,
    placed: Vec<Placed<'a>>,
    /// Where the corners of each one are, to know in the next picture how they moved.
    pub(crate) points: Vec<(u64, Vec<Vec3>)>,
}

struct Placed<'a> {
    sheet: &'a str,
    triangles: Range<u32>,
    has_moved: bool,
}

impl Prepared<'_> {
    pub(crate) fn have_moved(&self) -> bool {
        self.placed.iter().any(|it| it.has_moved)
    }

    /// A box around each puppet.
    pub(crate) fn boxes(&self) -> impl Iterator<Item = Item> {
        self.things.things().map(|(ball, _)| Item {
            id: 0,
            shape: forja_schema::Shape::Box,
            position: ball.middle.into(),
            rotation: Quat::IDENTITY.to_array(),
            size: [ball.radius * 2.0; 3],
            color: [1.0; 3],
        })
    }
}

impl Puppets {
    pub(crate) fn load(
        &mut self,
        device: &wgpu::Device,
        (views, sprites): (&Views, &Sprites),
        art: &Art,
    ) {
        let loaded = art.puppets.iter().filter_map(|(name, puppet)| {
            let (sheet, _) = sprites.sheet(&puppet.sheet)?;
            Some((name.clone(), Loaded::new(puppet, sheet)))
        });
        self.loaded = loaded.collect();
        if self.loaded.is_empty() {
            return;
        }
        if self.pipelines.is_empty() {
            self.pipelines = create_pipelines(device, views, sprites);
        }
        // Now and not with the first one, which may come in the middle of a game.
        for stage in [Stage::Picture, Stage::Depth, Stage::Shadows, Stage::Moved] {
            self.pipelines.get(&stage).map(LatePipeline::force);
        }
    }

    /// What names a puppet that is not there, to draw it as a shape and make the mistake visible.
    pub(crate) fn missing<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let missing = frame.puppets.iter().filter(|it| !self.loaded.contains_key(&it.actor.name));
        missing.map(|it| it.item)
    }

    /// With a grid, the feet of each puppet are at a whole pixel.
    pub(crate) fn prepare<'a>(
        &'a self,
        device: &wgpu::Device,
        (frame, sprites): (&Frame, &Sprites),
        grid: Option<&Grid>,
        past: Option<&Past>,
    ) -> Prepared<'a> {
        let mut prepared = Prepared::default();
        let (mut corners, mut triangles) = (Vec::new(), Vec::new());
        let mut last_places: Vec<Vec3> = Vec::new();
        let mut placed = Vec::new();
        for puppet in &frame.puppets {
            let Some(loaded) = self.loaded.get(&puppet.actor.name) else { continue };
            let Some((sheet, _)) = sprites.sheet(&loaded.sheet) else { continue };
            let start = triangles.len();
            let first = last_places.len();
            placed.clear();
            let (points, mark) = loaded.place(
                (puppet, sheet, frame.tick),
                grid,
                (&mut corners, &mut triangles, first),
                &mut placed,
            );
            let id = puppet.item.id;
            let key = if id == 0 { 0 } else { id ^ OF_PUPPET };
            let last = past.and_then(|past| past.points(key, &points));
            let has_moved = last.is_some_and(|last| last != points);
            last_places.extend(last.unwrap_or(&points));
            prepared.things.push(&[], Ball::of(&points), mark);
            let [start, end] =
                [start, triangles.len()].map(|index| u32::try_from(index).unwrap_or(u32::MAX));
            let sheet = loaded.sheet.as_str();
            prepared.placed.push(Placed { sheet, triangles: start..end, has_moved });
            prepared.points.push((key, points));
        }
        if triangles.is_empty() {
            return prepared;
        }
        let numbers = |numbers: &[f32]| numbers.iter().flat_map(|it| it.to_le_bytes()).collect();
        let corners: Vec<u8> = numbers(corners.as_flattened());
        let triangles: Vec<u8> = triangles.into_iter().flat_map(u32::to_le_bytes).collect();
        let last: Vec<u8> = if prepared.have_moved() {
            last_places.iter().flat_map(|it| it.to_array()).flat_map(f32::to_le_bytes).collect()
        } else {
            vec![0; BYTES_PER_PLACE as usize]
        };
        let (vertex, triangle) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
        let contents = [(&corners, vertex), (&triangles, triangle), (&last, vertex)];
        prepared.buffers = Some(contents.map(|(contents, usage)| {
            let label = Some("puppets");
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        }));
        prepared
    }

    /// The first group of bindings is already there. Only what is in `sight`.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
        (sprites, sight): (&Sprites, &Sight),
    ) {
        let pipeline = self.pipelines.get(&stage).zip(prepared.buffers.as_ref());
        let Some((pipeline, [corners, triangles, last])) = pipeline else { return };
        let seen = prepared.things.seen(0..prepared.things.count(), sight).into_iter().flatten();
        let seen = seen.filter_map(|place| prepared.placed.get(place as usize));
        let mut batches: Vec<(&str, Range<u32>)> = Vec::new();
        for placed in seen.filter(|it| stage != Stage::Moved || it.has_moved) {
            match batches.last_mut() {
                Some((sheet, triangles))
                    if *sheet == placed.sheet && triangles.end == placed.triangles.start =>
                {
                    triangles.end = placed.triangles.end;
                }
                _ => batches.push((placed.sheet, placed.triangles.clone())),
            }
        }
        if batches.is_empty() {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, corners.slice(..));
        if stage == Stage::Moved {
            pass.set_vertex_buffer(1, last.slice(..));
        }
        pass.set_index_buffer(triangles.slice(..), wgpu::IndexFormat::Uint32);
        for (sheet, triangles) in batches {
            let Some((_, [sheet, tiles])) = sprites.sheet(sheet) else { continue };
            pass.set_bind_group(1, sheet, &[]);
            pass.set_bind_group(2, tiles, &[]);
            pass.draw_indexed(triangles, 0, 0..1);
        }
    }
}

impl Loaded {
    fn new(puppet: &Puppet, sheet: &Sheet) -> Self {
        let skeleton = Skeleton::from(puppet);
        let part = |part| (Mesh::new(part, &skeleton, sheet.cell), Vec3::from(part.color));
        let parts = puppet.parts.iter().map(part).collect();
        Self { sheet: puppet.sheet.clone(), parts, skeleton }
    }

    /// Adds the corners and the triangles of a puppet, whose first corner is `first`. Returns where the
    /// corners are, and a number that changes with everything that is seen of it.
    fn place(
        &self,
        (puppet, sheet, tick): (&PlacedPuppet, &Sheet, u64),
        grid: Option<&Grid>,
        (corners, triangles, first): (&mut Vec<[f32; NUMBERS]>, &mut Vec<u32>, usize),
        placed: &mut Vec<Corner>,
    ) -> (Vec<Vec3>, u64) {
        let PlacedPuppet { actor, animation, item, .. } = puppet;
        let moments = animation.as_ref().map(|it| it.moments(tick)).unwrap_or_default();
        let bones = self.skeleton.pose(&moments, &actor.turn);
        let turn = Quat::from_array(item.rotation);
        let place = (item.position.into(), turn, item.size.into());
        let stand = Stand::new(place, self.skeleton.height, actor.flipped);
        let feet = stand.place(glam::Vec2::ZERO);
        let offset = grid.map_or(Vec3::ZERO, |grid| grid.offset_of_point(feet));
        let side = if actor.flipped { -1.0 } else { 1.0 };
        let cells = bones.drawings.iter().map(|drawing| {
            let animation = sheet.animations.get(drawing);
            animation.and_then(|it| it.cell_after(tick)).unwrap_or_default()
        });
        let cells: Vec<u32> = cells.collect();
        let mut points = Vec::new();
        // The one in front first, so that what it hides is not computed.
        for (rank, ((mesh, color), cell)) in self.parts.iter().zip(&cells).enumerate().rev() {
            let start = first.saturating_add(points.len());
            let start = u32::try_from(start).unwrap_or(u32::MAX);
            let of_triangle = |[a, b, c]: &[u32; 3]| {
                // Seen in a mirror, a triangle would be turned over.
                let corners = if actor.flipped { [*a, *c, *b] } else { [*a, *b, *c] };
                corners.map(|corner| corner.saturating_add(start))
            };
            triangles.extend(mesh.triangles.as_chunks().0.iter().flat_map(of_triangle));
            placed.clear();
            mesh.place(&bones, placed);
            let tint = *color * Vec3::from(item.color);
            corners.extend(placed.iter().map(|corner| {
                let position = stand.place(corner.at);
                points.push(position);
                let right = stand.turn(corner.right).normalize_or(Vec3::X);
                let up = stand.turn(corner.right.perp()).normalize_or(Vec3::Y);
                let [x, y, z] = position.to_array();
                let [right_x, right_y, right_z] = right.to_array();
                let [up_x, up_y, up_z] = up.to_array();
                [
                    x,
                    y,
                    z,
                    corner.cell.x,
                    corner.cell.y,
                    right_x,
                    right_y,
                    right_z,
                    up_x,
                    up_y,
                    up_z,
                    tint.x,
                    tint.y,
                    tint.z,
                    *cell as f32,
                    offset.x,
                    offset.y,
                    rank as f32,
                    side,
                ]
            }));
        }
        let numbers = item.position.into_iter().chain(item.rotation).chain(item.size);
        let numbers = numbers.chain(item.color).chain([side]).chain(bones.numbers());
        let mark = mark_of((&actor.name, numbers.map(f32::to_bits).collect::<Vec<_>>(), cells));
        (points, mark)
    }
}

fn create_pipelines(
    device: &wgpu::Device,
    views: &Views,
    sprites: &Sprites,
) -> BTreeMap<Stage, LatePipeline> {
    let source = concat!(
        include_str!("moved.wgsl"),
        include_str!("sprite.wgsl"),
        include_str!("puppet.wgsl")
    );
    let shader = Stage::compile(device, "puppets", source);
    let [sheet, tiles] = sprites.layouts();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("puppets"),
        bind_group_layouts: &[Some(&views.layout), Some(sheet), Some(tiles)],
        immediate_size: 0,
    });
    let stages =
        [Stage::Picture, Stage::Around, Stage::Room, Stage::Depth, Stage::Shadows, Stage::Moved];
    let late = |stage| {
        let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
        LatePipeline::new(Box::new(move || create_pipeline(&device, &layout, &shader, stage)))
    };
    stages.map(|stage| (stage, late(stage))).into()
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
) -> wgpu::RenderPipeline {
    let targets = stage.targets(None);
    let is_moved = stage == Stage::Moved;
    let corners = wgpu::VertexBufferLayout {
        array_stride: BYTES_PER_CORNER,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32x3, 4 => Float32x3,
            5 => Float32, 6 => Float32x2, 7 => Float32x2
        ],
    };
    let last = wgpu::VertexBufferLayout {
        array_stride: BYTES_PER_PLACE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![8 => Float32x3],
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("puppets"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if is_moved { "puppet_moved" } else { "puppet" }),
            compilation_options: stage.options(),
            buffers: &[Some(corners), is_moved.then_some(last)],
        },
        // Both sides are seen.
        primitive: Default::default(),
        depth_stencil: stage.depth(true),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(stage.entry_point()),
            compilation_options: stage.options(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
