use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use forja_assets::Texture;
use forja_puppets::{Corner, Mesh, Skeleton, Stand};
use forja_schema::{Blend, Part, Puppet, Sheet};
use glam::{Quat, UVec2, Vec2, Vec3};
use wgpu::util::DeviceExt;

use crate::device::Device;
use crate::grid::Grid;
use crate::late::LatePipeline;
use crate::order::Turn;
use crate::paints::{Mix, Painters, casts_shadow, paint_numbers};
use crate::past::Past;
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::sprite_drawers::{Corners, Program};
use crate::sprite_sheets::LoadedSheet;
use crate::sprites::Sprites;
use crate::view::{Stage, Views};
use crate::{Art, Frame, Item, PlacedPuppet, SheetArt};

/// Numbers of each corner in the graphics card.
const NUMBERS: usize = 21;
const BYTES_PER_PLACE: u64 = size_of::<[f32; 3]>() as u64;
/// Mixed with the number of an entity, whose hair may also remember its points.
const OF_PUPPET: u64 = 0x9e37_79b9_7f4a_7c15;

const PIXELS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite.wgsl"),
    include_str!("puppet.wgsl")
);
const SMOOTH: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite_smooth.wgsl"),
    include_str!("puppet.wgsl")
);

static CORNERS: Corners = Corners {
    entry_points: ["puppet", "puppet_moved"],
    buffer: wgpu::VertexBufferLayout {
        array_stride: size_of::<[f32; NUMBERS]>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32x3, 4 => Float32x3,
            5 => Float32, 6 => Float32x2, 7 => Float32x2, 8 => Float32x2
        ],
    },
    body: None,
    moves: wgpu::VertexBufferLayout {
        array_stride: BYTES_PER_PLACE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![9 => Float32x3],
    },
    topology: wgpu::PrimitiveTopology::TriangleList,
};

/// Draws the drawn characters with bones that were loaded before.
#[derive(Default)]
pub(crate) struct Puppets {
    loaded: BTreeMap<String, Loaded>,
    /// Made when a level first has puppets.
    pipelines: Option<Pipelines>,
}

struct Pipelines {
    /// What hides everything behind it.
    solid: BTreeMap<Stage, LatePipeline>,
    smooth_shadows: LatePipeline,
    /// What is mixed with what is behind, in pixels and smooth.
    painters: [Painters; 2],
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
    /// What hides everything behind it, and then what is mixed with it in the order of `turns`.
    placed: Vec<Placed<'a>>,
    /// When each of those that are mixed is drawn, in order.
    pub(crate) turns: Vec<Turn>,
    /// Where the corners of each one are, to know in the next picture how they moved.
    pub(crate) points: Vec<(u64, Vec<Vec3>)>,
}

struct Placed<'a> {
    sheet: &'a LoadedSheet,
    triangles: Range<u32>,
    has_moved: bool,
    is_solid: bool,
    mix: Mix,
    has_shadow: bool,
}

/// The corners and triangles of all puppets, before the graphics card has them.
#[derive(Default)]
struct Buffers {
    corners: Vec<[f32; NUMBERS]>,
    triangles: Vec<u32>,
    last: Vec<Vec3>,
    /// The corners of the part that is being placed.
    part: Vec<Corner>,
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
        device: &Device,
        (views, sprites): (&Views, &Sprites),
        art: &Art,
    ) {
        let loaded = art.puppets.iter().filter_map(|(name, puppet)| {
            Some((name.clone(), Loaded::new(puppet, art.sheets.get(&puppet.sheet)?)))
        });
        self.loaded = loaded.collect();
        if self.loaded.is_empty() {
            return;
        }
        let pipelines =
            self.pipelines.get_or_insert_with(|| Pipelines::new(device, views, sprites));
        let is_smooth = |it: &Loaded| sprites.sheet(&it.sheet).is_some_and(|it| it.sheet.smooth);
        for smooth in self.loaded.values().map(is_smooth).collect::<BTreeSet<_>>() {
            pipelines.get_ready(smooth, &art.blends);
        }
    }

    /// What names a puppet that is not there, to draw it as a shape and make the mistake visible.
    pub(crate) fn missing<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let missing = frame.puppets.iter().filter(|it| !self.loaded.contains_key(&it.actor.name));
        missing.map(|it| it.item)
    }

    /// With a grid, the feet of each puppet are at a whole pixel.
    pub(crate) fn prepare<'a>(
        &self,
        device: &wgpu::Device,
        (frame, sprites): (&Frame, &'a Sprites),
        grid: Option<&Grid>,
        past: Option<&Past>,
    ) -> Prepared<'a> {
        let mut prepared = Prepared::default();
        let known = frame.puppets.iter().filter_map(|puppet| {
            let loaded = self.loaded.get(&puppet.actor.name)?;
            let sheet = sprites.sheet(&loaded.sheet)?;
            let is_solid = !sheet.sheet.smooth && puppet.paint.is_default();
            let turn = Turn::new(frame, puppet.item.position.into(), puppet.paint.layer);
            Some((loaded, sheet, puppet, turn, is_solid))
        });
        let mut known: Vec<_> = known.collect();
        known.sort_by(|(.., a, is_solid), (.., b, is_other_solid)| {
            let first = is_other_solid.cmp(is_solid);
            first.then(if *is_solid { Ordering::Equal } else { a.compare(b) })
        });
        let mut buffers = Buffers::default();
        for (loaded, sheet, puppet, turn, is_solid) in known {
            let start = buffers.triangles.len();
            let (points, mark) =
                loaded.place((puppet, sheet, is_solid), (frame.tick, grid), &mut buffers);
            let id = puppet.item.id;
            let key = if id == 0 { 0 } else { id ^ OF_PUPPET };
            let last = past.and_then(|past| past.points(key, &points));
            let has_moved = is_solid && last.is_some_and(|last| last != points);
            buffers.last.extend(last.unwrap_or(&points));
            prepared.things.push(&[], Ball::of(&points), mark);
            let triangles = as_count(start)..as_count(buffers.triangles.len());
            let paint = &puppet.paint;
            let has_shadow = casts_shadow(paint);
            let mix = Mix::of(paint.blend);
            let placed = Placed { sheet, triangles, has_moved, is_solid, mix, has_shadow };
            prepared.placed.push(placed);
            prepared.points.push((key, points));
            if !is_solid {
                prepared.turns.push(turn);
            }
        }
        if !buffers.triangles.is_empty() {
            prepared.buffers = Some(buffers.finish(device, prepared.have_moved()));
        }
        prepared
    }

    /// Draws those in `sight` that hide everything behind them, or the shadows of all. The first
    /// group of bindings is already there.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
        (sprites, sight): (&Sprites, &Sight),
    ) {
        let Some(pipelines) = &self.pipelines else { return };
        let Some(solid) = pipelines.solid.get(&stage) else { return };
        let seen = prepared.things.seen(0..prepared.things.count(), sight).into_iter().flatten();
        let seen = seen.filter_map(|place| prepared.placed.get(place as usize));
        let is_wanted = |it: &&Placed<'_>| match stage {
            Stage::Shadows => it.has_shadow,
            Stage::Moved => it.has_moved,
            _ => it.is_solid,
        };
        let pipeline = |it: &Placed<'_>| {
            let is_smooth = stage == Stage::Shadows && it.sheet.sheet.smooth;
            if is_smooth { &pipelines.smooth_shadows } else { solid }
        };
        prepared.draw_runs(pass, seen.filter(is_wanted), pipeline, (sprites, stage));
    }

    /// Draws some of those that are mixed with what is behind, by their places in
    /// [`Prepared::turns`]. The first group of bindings is already there.
    pub(crate) fn draw_painted(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        (prepared, some): (&Prepared<'_>, Range<usize>),
        sprites: &Sprites,
    ) {
        let Some(pipelines) = &self.pipelines else { return };
        let [pixels, smooth] = &pipelines.painters;
        let painted = prepared.placed.iter().filter(|it| !it.is_solid);
        let some = painted.skip(some.start).take(some.len());
        let pipeline = |it: &Placed<'_>| {
            (if it.sheet.sheet.smooth { smooth } else { pixels }).get(stage, it.mix)
        };
        prepared.draw_runs(pass, some, pipeline, (sprites, stage));
    }
}

impl Prepared<'_> {
    /// Draws puppets in their order, those that follow each other and bind the same at once.
    fn draw_runs<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        some: impl Iterator<Item = &'a Placed<'a>>,
        pipeline_of: impl Fn(&Placed<'_>) -> &'a LatePipeline,
        (sprites, stage): (&Sprites, Stage),
    ) {
        let mut some = some.peekable();
        let Some([corners, triangles, last]) = &self.buffers else { return };
        if some.peek().is_none() {
            return;
        }
        pass.set_vertex_buffer(0, corners.slice(..));
        if stage == Stage::Moved {
            pass.set_vertex_buffer(1, last.slice(..));
        }
        pass.set_index_buffer(triangles.slice(..), wgpu::IndexFormat::Uint32);
        while let Some(first) = some.next() {
            let mut triangles = first.triangles.clone();
            while let Some(next) =
                some.next_if(|it| first.goes_with(it) && it.triangles.start == triangles.end)
            {
                triangles.end = next.triangles.end;
            }
            pass.set_pipeline(pipeline_of(first));
            sprites.bind_sheet(pass, first.sheet);
            pass.draw_indexed(triangles, 0, 0..1);
        }
    }
}

impl Placed<'_> {
    /// Whether both can be drawn at once.
    fn goes_with(&self, other: &Self) -> bool {
        self.mix == other.mix && std::ptr::eq(self.sheet, other.sheet)
    }
}

impl Buffers {
    /// Where the corners were is only written when something moved.
    fn finish(self, device: &wgpu::Device, have_moved: bool) -> [wgpu::Buffer; 3] {
        let corners = self.corners.as_flattened().iter().flat_map(|it| it.to_le_bytes()).collect();
        let triangles = self.triangles.into_iter().flat_map(u32::to_le_bytes).collect();
        let last = if have_moved { self.last } else { vec![Vec3::ZERO] };
        let last = last.iter().flat_map(|it| it.to_array()).flat_map(f32::to_le_bytes).collect();
        let (vertex, triangle) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
        let contents: [(Vec<u8>, _); 3] =
            [(corners, vertex), (triangles, triangle), (last, vertex)];
        contents.map(|(contents, usage)| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("puppets"),
                contents: &contents,
                usage,
            })
        })
    }
}

impl Loaded {
    fn new(puppet: &Puppet, art: &SheetArt) -> Self {
        let skeleton = Skeleton::from(puppet);
        let part = |part: &Part| {
            let poses = puppet.animations.values().flat_map(|it| &it.poses);
            let drawings = poses.filter_map(|pose| pose.drawing.get(&part.name));
            let seen = seen_of(art, drawings.chain([&part.drawing]));
            (Mesh::new(part, &skeleton, art.sheet.cell, seen), Vec3::from(part.color))
        };
        let parts = puppet.parts.iter().map(part).collect();
        Self { sheet: puppet.sheet.clone(), parts, skeleton }
    }

    /// Adds the corners and the triangles of a puppet. Returns where the corners are, and a number that
    /// changes with everything that is seen of it.
    fn place(
        &self,
        (puppet, sheet, is_solid): (&PlacedPuppet, &LoadedSheet, bool),
        (tick, grid): (u64, Option<&Grid>),
        buffers: &mut Buffers,
    ) -> (Vec<Vec3>, u64) {
        let PlacedPuppet { actor, animation, item, paint } = puppet;
        let moments = animation.as_ref().map(|it| it.moments(tick)).unwrap_or_default();
        let bones = self.skeleton.pose(&moments, &actor.turn);
        let turn = Quat::from_array(item.rotation);
        let place = (item.position.into(), turn, item.size.into());
        let stand = Stand::new(place, self.skeleton.height, actor.flipped);
        let feet = stand.place(Vec2::ZERO);
        let offset = grid.map_or(Vec3::ZERO, |grid| grid.offset_of_point(feet));
        let side = if actor.flipped { -1.0 } else { 1.0 };
        let cells = bones.drawings.iter().map(|drawing| {
            let animation = sheet.sheet.animations.get(drawing);
            let cell = animation.and_then(|it| it.cell_after(tick)).unwrap_or_default();
            sheet.number_of(cell)
        });
        let cells: Vec<u32> = cells.collect();
        let [opacity, mix] = paint_numbers(paint);
        let mut points = Vec::new();
        let mut place_part = |rank: usize, mesh: &Mesh, color: &Vec3, cell: u32| {
            let start = as_count(buffers.corners.len());
            let of_triangle = |[a, b, c]: &[u32; 3]| {
                // Seen in a mirror, a triangle would be turned over.
                let corners = if actor.flipped { [*a, *c, *b] } else { [*a, *b, *c] };
                corners.map(|corner| corner.saturating_add(start))
            };
            buffers.triangles.extend(mesh.triangles.as_chunks().0.iter().flat_map(of_triangle));
            buffers.part.clear();
            mesh.place(&bones, &mut buffers.part);
            let tint = *color * Vec3::from(item.color);
            buffers.corners.extend(buffers.part.iter().map(|corner| {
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
                    cell as f32,
                    offset.x,
                    offset.y,
                    rank as f32,
                    side,
                    opacity,
                    mix,
                ]
            }));
        };
        let parts = self.parts.iter().zip(&cells).enumerate();
        let mut add = |(rank, ((mesh, color), cell)): (usize, (&(Mesh, Vec3), &u32))| {
            place_part(rank, mesh, color, *cell);
        };
        if is_solid {
            // The one in front first, so that what it hides is not computed.
            parts.rev().for_each(&mut add);
        } else {
            parts.for_each(&mut add);
        }
        let numbers = item.position.into_iter().chain(item.rotation).chain(item.size);
        let numbers = numbers.chain(item.color).chain([side]).chain(bones.numbers());
        let mark = mark_of((&actor.name, numbers.map(f32::to_bits).collect::<Vec<_>>(), cells));
        (points, mark)
    }
}

impl Pipelines {
    fn new(device: &Device, views: &Views, sprites: &Sprites) -> Self {
        let layouts = sprites.layouts().map(|[sheet, tiles]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("puppets"),
                bind_group_layouts: &[Some(&views.layout), Some(sheet), Some(tiles)],
                immediate_size: 0,
            })
        });
        let [pixels, smooth] = layouts;
        let pixels = Program::new(device, ("puppets", Stage::SHARE, PIXELS), pixels, &CORNERS);
        let smooth =
            Program::new(device, ("smooth puppets", Stage::SHARE, SMOOTH), smooth, &CORNERS);
        let stages = [
            Stage::Picture,
            Stage::Around,
            Stage::Flat,
            Stage::Room,
            Stage::Depth,
            Stage::Shadows,
            Stage::Moved,
        ];
        Self {
            solid: stages.map(|stage| (stage, pixels.late((stage, false, None)))).into(),
            smooth_shadows: smooth.late((Stage::Shadows, false, None)),
            painters: [&pixels, &smooth]
                .map(|it| Painters::new(|stage, blend| it.late((stage, false, Some(blend))))),
        }
    }

    /// Makes now what draws a level, and not with its first puppet, which may come in the middle of a
    /// game.
    fn get_ready(&self, is_smooth: bool, blends: &[Blend]) {
        let [pixels, smooth] = &self.painters;
        let painters = if is_smooth { smooth } else { pixels };
        painters.get_ready(Mix::Over);
        blends.iter().for_each(|blend| painters.get_ready(Mix::of(*blend)));
        if is_smooth {
            LatePipeline::force(&self.smooth_shadows);
            return;
        }
        for stage in [Stage::Picture, Stage::Depth, Stage::Shadows, Stage::Moved] {
            self.solid.get(&stage).map(LatePipeline::force);
        }
    }
}

/// Two corners, from 0 to 1, of the piece of a cell where all of `drawings` have something. What is
/// clear around them would take time to draw.
fn seen_of<'a>(art: &SheetArt, drawings: impl Iterator<Item = &'a String>) -> [Vec2; 2] {
    let SheetArt { sheet, image, .. } = art;
    let cells = drawings.filter_map(|name| sheet.animations.get(name)).flat_map(|it| &it.cells);
    let cells: BTreeSet<u32> = cells.copied().collect();
    let (mut low, mut high) = (UVec2::MAX, UVec2::ZERO);
    for cell in cells {
        let (start, end) = opaque_part(sheet, image, cell);
        (low, high) = (low.min(start), high.max(end));
    }
    if low.cmpge(high).any() {
        return [Vec2::ZERO; 2];
    }
    // A smaller drawing also shows a little of what is around each pixel.
    let size = UVec2::from(sheet.cell);
    let more = if sheet.smooth { size.map(|it| (it / 32).max(2)) } else { UVec2::ONE };
    let high = high.saturating_add(more).min(size);
    [low.saturating_sub(more), high].map(|it| it.as_vec2() / size.as_vec2())
}

/// The first pixel to the right and down of a cell that is not clear, and the one after the last.
fn opaque_part(sheet: &Sheet, image: &Texture, cell: u32) -> (UVec2, UVec2) {
    let [width, height] = sheet.cell;
    let columns = image.width.checked_div(width).unwrap_or_default().max(1);
    let (column, row) = (cell.checked_rem(columns), cell.checked_div(columns));
    let left = column.unwrap_or_default().saturating_mul(width) as usize;
    let top = row.unwrap_or_default().saturating_mul(height) as usize;
    let least = if sheet.smooth { 1 } else { 128 };
    let pixels = image.rgba.as_chunks::<4>().0;
    let (mut low, mut high) = (UVec2::MAX, UVec2::ZERO);
    let lines = pixels.chunks_exact((image.width as usize).max(1)).skip(top);
    for (y, line) in (0..height).zip(lines) {
        for (x, [.., opacity]) in (0..width).zip(line.iter().skip(left)) {
            if *opacity >= least {
                low = low.min(UVec2::new(x, y));
                high = high.max(UVec2::new(x.saturating_add(1), y.saturating_add(1)));
            }
        }
    }
    (low, high)
}

fn as_count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
