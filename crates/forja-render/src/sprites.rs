use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use forja_schema::{Blend, Paint, Sheet, TileMap};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::grid::Grid;
use crate::order::Turn;
use crate::paints::{Mix, Painters, paint_numbers};
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::sprite_sheets::{LoadedSheet, SheetLayouts, create_layout, upload};
use crate::view::{LatePipeline, Stage, Views};
use crate::{Art, Frame, Item, PlacedMap, PlacedSprite};

const VERTICES: u32 = 4;
const NUMBERS: usize = 18;
/// The cell of a map, whose tiles say their own.
const EACH_TILE: f32 = -1.0;
/// Places of `cells` in the shader, one for each animation of a sheet.
const CELLS: usize = forja_schema::MAX_ANIMATIONS;
/// What is less opaque than this casts no shadow, like a pixel.
pub(crate) const CASTS: f32 = 0.5;

const PIXELS: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite.wgsl")
);
const SMOOTH: &str = concat!(
    include_str!("moved.wgsl"),
    include_str!("sprite_place.wgsl"),
    include_str!("sprite_smooth.wgsl")
);

/// Draws the sprites and tile maps that were loaded before.
pub(crate) struct Sprites {
    picture: LatePipeline,
    around: LatePipeline,
    room: LatePipeline,
    depth: LatePipeline,
    shadows: LatePipeline,
    moved: LatePipeline,
    smooth_shadows: LatePipeline,
    /// What is mixed with what is behind, in pixels and smooth.
    painters: [Painters; 2],
    layouts: SheetLayouts,
    tiles: wgpu::BindGroupLayout,
    sheets: BTreeMap<String, LoadedSheet>,
    maps: BTreeMap<String, LoadedMap>,
    /// What a sprite binds where a map has its tiles.
    one_tile: wgpu::BindGroup,
}

struct LoadedMap {
    sheet: String,
    tiles: wgpu::TextureView,
}

/// The sprites and maps of one picture, ready to draw.
pub(crate) struct Prepared<'a> {
    places: wgpu::Buffer,
    /// What hides everything behind it, in any order.
    solid: Vec<Batch<'a>>,
    /// What is mixed with what is behind.
    painted: Vec<Painted<'a>>,
    /// When each of `painted` is drawn, in order.
    pub(crate) turns: Vec<Turn>,
    /// What `places` has.
    pub(crate) things: Places,
    pub(crate) moves: Option<Moves>,
}

/// Images of the same sheet, drawn together.
struct Batch<'a> {
    sheet: &'a wgpu::BindGroup,
    /// Nothing for sprites.
    tiles: Option<wgpu::BindGroup>,
    places: Range<u32>,
}

/// One thing that is mixed with what is behind.
struct Painted<'a> {
    batch: Batch<'a>,
    is_smooth: bool,
    mix: Mix,
    has_shadow: bool,
}

/// An image before the graphics card knows it.
struct Placed<'a> {
    sheet: &'a LoadedSheet,
    tiles: Option<wgpu::BindGroup>,
    place: Place,
    item: &'a Item,
    paint: Paint,
    mark: u64,
}

impl Sprites {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, views: &Views) -> Self {
        let layouts = SheetLayouts::new(device);
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let places = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let tiles = create_layout(device, "tiles", &[places, numbers]);
        let program = |label, source, sheet| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(&views.layout), Some(sheet), Some(&tiles)],
                immediate_size: 0,
            });
            Program::new(device, (label, source), layout, &IMAGE)
        };
        let pixels = program("sprites", PIXELS, &layouts.pixels);
        let smooth = program("smooth sprites", SMOOTH, &layouts.smooth);
        let late = |stage| pixels.late(stage, None);
        let painters =
            [&pixels, &smooth].map(|it| Painters::new(|stage, blend| it.late(stage, Some(blend))));
        let tile = upload(device, queue, wgpu::TextureFormat::R16Uint, (1, 1), &[0; 2]);
        let one_tile = bind_tiles(device, &tiles, &tile, &[]);
        Self {
            picture: late(Stage::Picture),
            around: late(Stage::Around),
            room: late(Stage::Room),
            depth: late(Stage::Depth),
            shadows: late(Stage::Shadows),
            moved: late(Stage::Moved),
            smooth_shadows: smooth.late(Stage::Shadows, None),
            painters,
            layouts,
            tiles,
            sheets: BTreeMap::new(),
            maps: BTreeMap::new(),
            one_tile,
        }
    }

    /// What the shaders of sheets in pixels and of smooth ones bind after the first group.
    pub(crate) fn layouts(&self) -> [[&wgpu::BindGroupLayout; 2]; 2] {
        [&self.layouts.pixels, &self.layouts.smooth].map(|sheet| [sheet, &self.tiles])
    }

    /// A loaded sheet.
    pub(crate) fn sheet(&self, name: &str) -> Option<&LoadedSheet> {
        self.sheets.get(name)
    }

    /// Binds a sheet to draw single cells of it.
    pub(crate) fn bind_sheet(&self, pass: &mut wgpu::RenderPass<'_>, sheet: &LoadedSheet) {
        pass.set_bind_group(1, &sheet.bindings, &[]);
        pass.set_bind_group(2, &self.one_tile, &[]);
    }

    pub(crate) fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, art: &Art) {
        // Now and not with the first one, which may come in the middle of a game.
        let has = |smooth| art.sheets.values().any(|it| it.sheet.smooth == smooth);
        let [pixels, smooth] = &self.painters;
        if has(false) {
            for pipeline in [&self.picture, &self.depth, &self.shadows, &self.moved] {
                LatePipeline::force(pipeline);
            }
            pixels.get_ready(Mix::Over);
        }
        if has(true) {
            LatePipeline::force(&self.smooth_shadows);
            smooth.get_ready(Mix::Over);
        }
        for blend in &art.blends {
            if has(false) {
                pixels.get_ready(Mix::of(*blend));
            }
            if has(true) {
                smooth.get_ready(Mix::of(*blend));
            }
        }
        let mipmaps = OnceCell::new();
        let sheets = art.sheets.iter();
        let load = |sheet| self.layouts.load((device, queue), sheet, &mipmaps);
        self.sheets = sheets.map(|(name, sheet)| (name.clone(), load(sheet))).collect();
        let maps = art.maps.iter().filter_map(|(name, map)| {
            let sheet = &self.sheets.get(&map.sheet)?.sheet;
            let (size, bytes) = tile_bytes(map, sheet);
            let tiles = upload(device, queue, wgpu::TextureFormat::R16Uint, size, &bytes);
            Some((name.clone(), LoadedMap { sheet: map.sheet.clone(), tiles }))
        });
        self.maps = maps.collect();
    }

    /// What names a sheet, an animation or a map that is not there, to draw it as a shape and make
    /// the mistake visible.
    pub(crate) fn missing<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let sprites = frame.sprites.iter().filter(|it| self.cell_of(it, frame.tick).is_none());
        let maps = frame.maps.iter().filter(|it| !self.maps.contains_key(&it.map));
        sprites.map(|it| it.item).chain(maps.map(|it| it.item))
    }

    /// The sheet of a sprite and the cell that it shows.
    fn cell_of(&self, placed: &PlacedSprite, tick: u64) -> Option<(&LoadedSheet, u32)> {
        let sprite = &placed.sprite;
        let sheet = self.sheets.get(&sprite.sheet)?;
        let animation = sheet.sheet.animations.get(&sprite.animation)?;
        Some((sheet, animation.cell_after(tick.saturating_sub(sprite.start))?))
    }

    /// With a grid, each image starts at a whole pixel.
    pub(crate) fn prepare<'a>(
        &'a self,
        device: &wgpu::Device,
        frame: &'a Frame,
        grid: Option<&Grid>,
        past: Option<&Past>,
    ) -> Prepared<'a> {
        let sprites = frame.sprites.iter().filter_map(|placed| {
            let (sheet, cell) = self.cell_of(placed, frame.tick)?;
            let PlacedSprite { sprite, item, paint } = placed;
            let cell = sheet.number_of(cell) as f32;
            let place = Place::new(item, grid, cell, sprite.flipped, paint);
            let mark = mark_of(&sprite.sheet);
            let placed = Placed { sheet, tiles: None, place, item, paint: *paint, mark };
            Some((sprite.sheet.as_str(), placed))
        });
        let mut by_sheet: BTreeMap<&str, Vec<Placed<'_>>> = BTreeMap::new();
        let mut painted = Vec::new();
        for (name, placed) in sprites {
            if placed.is_solid() {
                by_sheet.entry(name).or_default().push(placed);
            } else {
                painted.push(placed);
            }
        }
        let maps =
            frame.maps.iter().filter_map(|it| self.place_map(device, it, (frame.tick, grid)));
        let (maps, painted_maps): (Vec<_>, Vec<_>) = maps.partition(Placed::is_solid);
        // Maps are usually behind, so at the same distance they go first.
        let turn = |it: Placed<'a>| (Turn::new(frame, it.item.position.into(), it.paint.layer), it);
        let mut painted: Vec<_> = painted_maps.into_iter().chain(painted).map(turn).collect();
        painted.sort_by(|(a, _), (b, _)| a.compare(b));

        let (mut things, mut steps) = (Places::default(), Steps::default());
        let mut add = |placed: &Placed<'_>| {
            let place = things.count();
            things.push(&to_bytes(&placed.place.0), Ball::around(placed.item), placed.mark);
            steps.push(past, placed.item, false);
            place..things.count()
        };
        let mut solid: Vec<Batch<'_>> = Vec::new();
        for group in by_sheet.into_values().chain(maps.into_iter().map(|map| vec![map])) {
            let mut batch: Option<Batch<'_>> = None;
            for mut placed in group {
                let places = add(&placed);
                let batch = batch.get_or_insert_with(|| placed.batch(places.clone()));
                batch.places.end = places.end;
            }
            solid.extend(batch);
        }
        let turns = painted.iter().map(|(turn, _)| *turn).collect();
        let painted = painted.into_iter().map(|(_, mut placed)| {
            let places = add(&placed);
            Painted {
                batch: placed.batch(places),
                is_smooth: placed.sheet.sheet.smooth,
                mix: Mix::of(placed.paint.blend),
                has_shadow: placed.paint.blend == Blend::Over && placed.paint.opacity >= CASTS,
            }
        });
        let painted = painted.collect();
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("places of the sprites"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        Prepared { places, solid, painted, turns, things, moves: steps.finish(device) }
    }

    fn place_map<'a>(
        &'a self,
        device: &wgpu::Device,
        PlacedMap { map: name, item, paint }: &'a PlacedMap,
        (tick, grid): (u64, Option<&Grid>),
    ) -> Option<Placed<'a>> {
        let map = self.maps.get(name)?;
        let sheet = self.sheets.get(&map.sheet)?;
        let cell = |it: &forja_schema::Animation| it.cell_after(tick).unwrap_or_default();
        let animations = sheet.sheet.animations.values();
        let cells: Vec<u32> = animations.map(|it| sheet.number_of(cell(it))).collect();
        let tiles = Some(bind_tiles(device, &self.tiles, &map.tiles, &cells));
        let place = Place::new(item, grid, EACH_TILE, false, paint);
        Some(Placed { sheet, tiles, place, item, paint: *paint, mark: mark_of((name, cells)) })
    }

    /// Draws what hides everything behind it, or the shadows of all. The first group of bindings is
    /// already there.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
    ) {
        let moves = prepared.moves.as_ref().filter(|_| stage == Stage::Moved);
        if stage == Stage::Moved && moves.is_none() {
            return;
        }
        let pipeline = match stage {
            Stage::Picture => &self.picture,
            Stage::Around => &self.around,
            Stage::Room => &self.room,
            Stage::Depth => &self.depth,
            Stage::Shadows => &self.shadows,
            Stage::Moved => &self.moved,
            Stage::Shiny => return,
        };
        pass.set_vertex_buffer(0, prepared.places.slice(..));
        if let Some(moves) = moves {
            pass.set_vertex_buffer(1, moves.buffer.slice(..));
        }
        if !prepared.solid.is_empty() {
            pass.set_pipeline(pipeline);
        }
        for batch in &prepared.solid {
            self.bind(pass, batch);
            let places = vec![batch.places.clone()];
            for places in moves.map_or(places.clone(), |moves| moves.among(places)) {
                pass.draw(0..VERTICES, places);
            }
        }
        if stage == Stage::Shadows {
            for is_smooth in [false, true] {
                let pipeline = if is_smooth { &self.smooth_shadows } else { &self.shadows };
                let wanted = |it: &&Painted<'_>| it.has_shadow && it.is_smooth == is_smooth;
                self.draw_runs(pass, prepared.painted.iter().filter(wanted), |_| pipeline);
            }
        }
    }

    /// Draws some of those that are mixed with what is behind, by their places in
    /// [`Prepared::turns`]. The first group of bindings is already there.
    pub(crate) fn draw_painted(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        (prepared, some): (&Prepared<'_>, Range<usize>),
    ) {
        let [pixels, smooth] = &self.painters;
        pass.set_vertex_buffer(0, prepared.places.slice(..));
        let some = prepared.painted.get(some).unwrap_or_default();
        self.draw_runs(pass, some.iter(), |it| {
            (if it.is_smooth { smooth } else { pixels }).get(stage, it.mix)
        });
    }

    /// Draws things in their order, those that follow each other and bind the same at once.
    fn draw_runs<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        some: impl Iterator<Item = &'a Painted<'a>>,
        pipeline_of: impl Fn(&Painted<'_>) -> &'a LatePipeline,
    ) {
        let mut some = some.peekable();
        let mut last: Option<&LatePipeline> = None;
        while let Some(first) = some.next() {
            let mut places = first.batch.places.clone();
            while let Some(next) =
                some.next_if(|it| first.goes_with(it) && it.batch.places.start == places.end)
            {
                places.end = next.batch.places.end;
            }
            let pipeline = pipeline_of(first);
            if !last.is_some_and(|last| std::ptr::eq(last, pipeline)) {
                pass.set_pipeline(pipeline);
                last = Some(pipeline);
            }
            self.bind(pass, &first.batch);
            pass.draw(0..VERTICES, places);
        }
    }

    fn bind(&self, pass: &mut wgpu::RenderPass<'_>, batch: &Batch<'_>) {
        pass.set_bind_group(1, batch.sheet, &[]);
        pass.set_bind_group(2, batch.tiles.as_ref().unwrap_or(&self.one_tile), &[]);
    }
}

impl Prepared<'_> {
    /// Whether some of what is mixed with what is behind may be seen, by its place in `turns`.
    pub(crate) fn is_seen(&self, index: usize, sight: &Sight) -> bool {
        let place = self.painted.get(index).map(|it| it.batch.places.start);
        place.and_then(|place| self.things.ball(place)).is_some_and(|ball| sight.sees(ball))
    }
}

impl Painted<'_> {
    /// Whether both can be drawn at once.
    fn goes_with(&self, other: &Self) -> bool {
        self.mix == other.mix
            && self.is_smooth == other.is_smooth
            && std::ptr::eq(self.batch.sheet, other.batch.sheet)
            && self.batch.tiles.is_none()
            && other.batch.tiles.is_none()
    }
}

impl<'a> Placed<'a> {
    /// Whether it hides everything behind it and goes in any order.
    fn is_solid(&self) -> bool {
        !self.sheet.sheet.smooth && self.paint.is_default()
    }

    /// Takes its tiles.
    fn batch(&mut self, places: Range<u32>) -> Batch<'a> {
        Batch { sheet: &self.sheet.bindings, tiles: self.tiles.take(), places }
    }
}

/// Where an image goes, as the shader's vertex attributes expect it.
struct Place([f32; NUMBERS]);

impl Place {
    fn new(item: &Item, grid: Option<&Grid>, cell: f32, is_flipped: bool, paint: &Paint) -> Self {
        let turn = Quat::from_array(item.rotation);
        let [width, height, _] = item.size;
        let [x, y, z] = item.position;
        let [right_x, right_y, right_z] = (turn * Vec3::X * width).to_array();
        let [up_x, up_y, up_z] = (turn * Vec3::Y * height).to_array();
        let [red, green, blue] = item.color;
        let offset = grid.map_or(Vec3::ZERO, |grid| grid.offset_of(item));
        let flip = f32::from(u8::from(is_flipped));
        let [opacity, mix] = paint_numbers(paint);
        Self([
            x, y, z, right_x, right_y, right_z, up_x, up_y, up_z, red, green, blue, cell, offset.x,
            offset.y, flip, opacity, mix,
        ])
    }
}

/// What a shader reads of each corner of an image.
pub(crate) struct Corners {
    /// Its functions for each corner in a picture, and for how it moved.
    pub(crate) entry_points: [&'static str; 2],
    pub(crate) buffer: wgpu::VertexBufferLayout<'static>,
    /// What only the second function reads.
    pub(crate) moves: wgpu::VertexBufferLayout<'static>,
    pub(crate) topology: wgpu::PrimitiveTopology,
}

/// The four corners of a sprite or a map.
static IMAGE: Corners = Corners {
    entry_points: ["vertex", "vertex_moved"],
    buffer: wgpu::VertexBufferLayout {
        array_stride: size_of::<[f32; NUMBERS]>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32,
            5 => Float32x2, 6 => Float32, 8 => Float32x2
        ],
    },
    moves: Moves::LAYOUT,
    topology: wgpu::PrimitiveTopology::TriangleStrip,
};

/// A shader, compiled when something first needs it, and what it binds.
pub(crate) struct Program {
    device: wgpu::Device,
    label: &'static str,
    source: &'static str,
    layout: wgpu::PipelineLayout,
    shader: Arc<OnceLock<wgpu::ShaderModule>>,
    corners: &'static Corners,
}

impl Program {
    pub(crate) fn new(
        device: &wgpu::Device,
        (label, source): (&'static str, &'static str),
        layout: wgpu::PipelineLayout,
        corners: &'static Corners,
    ) -> Self {
        let (device, shader) = (device.clone(), Arc::default());
        Self { device, label, source, layout, shader, corners }
    }

    /// With `blend`, what is mixed with what is behind.
    pub(crate) fn late(&self, stage: Stage, blend: Option<wgpu::BlendState>) -> LatePipeline {
        let (device, layout, shader) =
            (self.device.clone(), self.layout.clone(), Arc::clone(&self.shader));
        let (label, source, corners) = (self.label, self.source, self.corners);
        LatePipeline::new(Box::new(move || {
            let shader = shader.get_or_init(|| Stage::compile(&device, label, source));
            create_pipeline(&device, (&layout, shader, corners), stage, blend)
        }))
    }
}

/// Columns and rows of `map`, and for each tile 0 or 1 plus the place of its animation in `sheet`.
fn tile_bytes(map: &TileMap, sheet: &Sheet) -> ((u32, u32), Vec<u8>) {
    let numbers: BTreeMap<&str, u16> =
        sheet.animations.keys().map(String::as_str).zip(1..).collect();
    let (columns, rows) = map.size();
    let mut tiles = vec![0_u16; columns.saturating_mul(rows)];
    for (column, row, animation) in map.tiles() {
        let place = row.saturating_mul(columns).saturating_add(column);
        if let (Some(tile), Some(number)) = (tiles.get_mut(place), numbers.get(animation)) {
            *tile = *number;
        }
    }
    let bytes = tiles.into_iter().flat_map(u16::to_le_bytes).collect();
    ((as_count(columns), as_count(rows)), bytes)
}

fn as_count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}

fn bind_tiles(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    tiles: &wgpu::TextureView,
    cells: &[u32],
) -> wgpu::BindGroup {
    let cells = cells.iter().copied().chain(std::iter::repeat(0)).take(CELLS);
    let cells = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cells"),
        contents: &cells.flat_map(u32::to_le_bytes).collect::<Vec<_>>(),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tiles"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(tiles),
            },
            wgpu::BindGroupEntry { binding: 1, resource: cells.as_entire_binding() },
        ],
    })
}

fn create_pipeline(
    device: &wgpu::Device,
    (layout, shader, corners): (&wgpu::PipelineLayout, &wgpu::ShaderModule, &Corners),
    stage: Stage,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    let entry_point = if blend.is_some() { "fragment_painted" } else { stage.entry_point() };
    let targets = stage.targets(blend);
    let (is_moved, [seen, moved]) = (stage == Stage::Moved, corners.entry_points);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sprites"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(if is_moved { moved } else { seen }),
            compilation_options: stage.options(),
            buffers: &[Some(corners.buffer.clone()), is_moved.then(|| corners.moves.clone())],
        },
        primitive: wgpu::PrimitiveState { topology: corners.topology, ..Default::default() },
        depth_stencil: stage.depth(blend.is_none()),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry_point),
            compilation_options: stage.options(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}
