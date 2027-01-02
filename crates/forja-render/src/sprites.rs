use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use forja_schema::{Animation, Paint};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::device::Device;
use crate::flat_bounces::Region;
use crate::flat_shadows::number_of_map;
use crate::frame::{item_bytes, to_bytes};
use crate::grid::Grid;
use crate::late::LatePipeline;
use crate::order::Turn;
use crate::paints::{Mix, casts_shadow, paint_numbers};
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::sprite_drawers::{AllDrawers, Kind};
use crate::sprite_sheets::{LoadedSheet, SheetLayouts, create_layout, upload};
use crate::tile_maps::{LoadedMap, Tiles};
use crate::view::{Stage, Views};
use crate::{Art, Frame, Item, PlacedLamp, PlacedMap, PlacedSprite, SheetArt};

const VERTICES: u32 = 4;
pub(crate) const NUMBERS: usize = 21;
/// The cell of a map, whose tiles say their own.
const EACH_TILE: f32 = -1.0;
/// Places of `cells` in the shader, one for each animation of a sheet.
const CELLS: usize = forja_schema::MAX_ANIMATIONS;

/// Draws the sprites and tile maps that were loaded before.
pub(crate) struct Sprites {
    drawers: AllDrawers,
    layouts: SheetLayouts,
    tiles: wgpu::BindGroupLayout,
    sheets: BTreeMap<String, LoadedSheet>,
    maps: BTreeMap<String, LoadedMap>,
    /// What a sprite binds where a map has its tiles.
    one_tile: wgpu::BindGroup,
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
    /// Of the tiles of each map of the picture, in the same order.
    versions: Vec<Option<u64>>,
}

/// Images of the same sheet, drawn together.
struct Batch<'a> {
    sheet: &'a wgpu::BindGroup,
    /// Nothing for sprites.
    tiles: Option<wgpu::BindGroup>,
    places: Range<u32>,
    is_smooth: bool,
    /// The body that each place has, in [`Bodies::corners`](crate::bodies::Bodies). Nothing when it is flat.
    body: Option<(&'a wgpu::Buffer, Range<u32>)>,
}

/// One thing that is mixed with what is behind.
struct Painted<'a> {
    batch: Batch<'a>,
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
    /// The number in its image of the cell that it shows, when it has thickness.
    thick: Option<u32>,
}

impl Sprites {
    pub(crate) fn new(device: &Device, queue: &wgpu::Queue, views: &Views) -> Self {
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
        let depths = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let tiles = create_layout(device, "tiles", &[places, numbers, depths]);
        let drawers = AllDrawers::new(device, &views.layout, &layouts, &tiles);
        let tile = upload(device, queue, wgpu::TextureFormat::Rg16Uint, (1, 1), &[0; 4]);
        let whole = upload(device, queue, wgpu::TextureFormat::R8Unorm, (1, 1), &[255]);
        let one_tile = bind_tiles(device, &tiles, (&tile, &whole), (&[], [0.0; 4]));
        Self { drawers, layouts, tiles, sheets: BTreeMap::new(), maps: BTreeMap::new(), one_tile }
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
        let is_smooth = |name| art.sheets.get(name).map(|it: &SheetArt| it.sheet.smooth);
        let sprites =
            art.sheets.values().map(|it| Kind { is_smooth: it.sheet.smooth, has_tiles: false });
        let maps = art.maps.values().filter_map(|it| is_smooth(&it.sheet));
        let maps = maps.map(|is_smooth| Kind { is_smooth, has_tiles: true });
        for kind in sprites.chain(maps) {
            self.drawers.of(kind).get_ready(&art.blends);
        }
        for it in art.sheets.values().filter(|it| it.sheet.thick) {
            let drawers = self.drawers.thick(it.sheet.smooth);
            for stage in [Stage::Picture, Stage::Depth, Stage::Shadows, Stage::Moved] {
                drawers.get(&stage).map(LatePipeline::force);
            }
        }
        let mipmaps = OnceCell::new();
        let sheets = art.sheets.iter();
        let load = |sheet| self.layouts.load((device, queue), sheet, &mipmaps);
        self.sheets = sheets.map(|(name, sheet)| (name.clone(), load(sheet))).collect();
        let maps = art.maps.iter().filter_map(|(name, map)| {
            let sheet = &self.sheets.get(&map.sheet)?.sheet;
            Some((name.clone(), LoadedMap::new(device, queue, map, sheet)))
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

    /// The sheet of a sprite and the cell that it shows, by its number in the image.
    fn cell_of(&self, placed: &PlacedSprite, tick: u64) -> Option<(&LoadedSheet, u32)> {
        let sprite = &placed.sprite;
        let sheet = self.sheets.get(&sprite.sheet)?;
        let animation = sheet.sheet.animations.get(&sprite.animation)?;
        let cell = animation.cell_after(tick.saturating_sub(sprite.start))?;
        Some((sheet, cell))
    }

    /// With a grid, each image starts at a whole pixel.
    pub(crate) fn prepare<'a>(
        &'a self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        frame: &'a Frame,
        grid: Option<&Grid>,
        past: Option<&Past>,
    ) -> Prepared<'a> {
        let sprites = (1_u32..).zip(&frame.sprites).filter_map(|(number, placed)| {
            let (sheet, cell) = self.cell_of(placed, frame.tick)?;
            let PlacedSprite { sprite, item, paint, blocks_light } = placed;
            // Its own edges leave all of it in the light.
            let blocks = if *blocks_light { [number as f32, f32::MAX] } else { [0.0; 2] };
            let number = sheet.number_of(cell) as f32;
            let place = Place::new(item, grid, number, sprite.flipped, blocks, paint);
            let mark = mark_of(&sprite.sheet);
            let thick = sheet.bodies.as_ref().filter(|_| paint.is_default()).map(|_| cell);
            let placed = Placed { sheet, tiles: None, place, item, paint: *paint, mark, thick };
            Some((sprite.sheet.as_str(), placed))
        });
        // Those with thickness also by their cell, because each has its own body.
        let mut by_sheet: BTreeMap<(&str, Option<u32>), Vec<Placed<'_>>> = BTreeMap::new();
        let mut painted = Vec::new();
        for (name, placed) in sprites {
            if placed.is_solid() {
                by_sheet.entry((name, placed.thick)).or_default().push(placed);
            } else {
                painted.push(placed);
            }
        }
        let tiles = self.tiles_of((device, queue), frame);
        let versions = tiles.iter().map(|it| it.as_ref().map(|it| it.version)).collect();
        let maps = tiles.into_iter().enumerate();
        let maps =
            maps.filter_map(|(index, tiles)| self.place_map(device, (frame, index), tiles?, grid));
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
        for group in by_sheet.values_mut() {
            put_nearest_first(frame, group);
        }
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
                mix: Mix::of(placed.paint.blend),
                has_shadow: casts_shadow(&placed.paint),
            }
        });
        let painted = painted.collect();
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("places of the sprites"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let moves = steps.finish(device);
        Prepared { places, solid, painted, turns, things, moves, versions }
    }

    /// The tiles of each map of a picture as they are now; nothing for one that was not loaded.
    fn tiles_of(&self, card: (&wgpu::Device, &wgpu::Queue), frame: &Frame) -> Vec<Option<Tiles>> {
        let mut found: Vec<Option<Tiles>> = frame.maps.iter().map(|_| None).collect();
        for (name, map) in &self.maps {
            let placed = frame.maps.iter().zip(&mut found).filter(|(it, _)| it.map == *name);
            let (changes, places): (Vec<_>, Vec<_>) =
                placed.map(|(it, place)| (&it.changes, place)).unzip();
            for (place, tiles) in places.into_iter().zip(map.follow(card, name, &changes)) {
                *place = Some(tiles);
            }
        }
        found
    }

    fn place_map<'a>(
        &'a self,
        device: &wgpu::Device,
        (frame, index): (&'a Frame, usize),
        Tiles { view, dug, rim, version }: Tiles,
        grid: Option<&Grid>,
    ) -> Option<Placed<'a>> {
        let PlacedMap { map: name, item, paint, blocks_light, .. } = frame.maps.get(index)?;
        let map = self.maps.get(name)?;
        let sheet = self.sheets.get(&map.sheet)?;
        let cell = |it: &Animation| it.cell_after(frame.tick).unwrap_or_default();
        let animations = sheet.sheet.animations.values();
        let cells: Vec<u32> = animations.map(|it| sheet.number_of(cell(it))).collect();
        let mark = mark_of((name, &cells, version));
        let tiles = Some(bind_tiles(device, &self.tiles, (&view, &dug), (&cells, rim)));
        // The light goes a tile into the ground.
        let [width, height, _] = item.size;
        let (columns, rows) = (view.texture().width(), view.texture().height());
        let deep = (width / columns as f32).min(height / rows as f32);
        let number = number_of_map(frame, index) as f32;
        let blocks = if *blocks_light { [number, deep] } else { [0.0; 2] };
        let place = Place::new(item, grid, EACH_TILE, false, blocks, paint);
        Some(Placed { sheet, tiles, place, item, paint: *paint, mark, thick: None })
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
        pass.set_vertex_buffer(0, prepared.places.slice(..));
        if let Some(moves) = moves {
            pass.set_vertex_buffer(1, moves.buffer.slice(..));
        }
        let mut has_tiles = None;
        for batch in prepared.solid.iter().filter(|it| it.body.is_none()) {
            if has_tiles != Some(batch.tiles.is_some()) {
                let kind = Kind { is_smooth: false, has_tiles: batch.tiles.is_some() };
                let Some(pipeline) = self.drawers.of(kind).solid(stage) else { return };
                pass.set_pipeline(pipeline);
                has_tiles = Some(kind.has_tiles);
            }
            self.bind(pass, batch);
            let places = vec![batch.places.clone()];
            for places in moves.map_or(places.clone(), |moves| moves.among(places)) {
                pass.draw(0..VERTICES, places);
            }
        }
        for batch in &prepared.solid {
            let Some((corners, body)) = &batch.body else { continue };
            let drawers = self.drawers.thick(batch.is_smooth);
            let Some(pipeline) = drawers.get(&stage) else { return };
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(2, corners.slice(..));
            self.bind(pass, batch);
            let places = vec![batch.places.clone()];
            for places in moves.map_or(places.clone(), |moves| moves.among(places)) {
                pass.draw(body.clone(), places);
            }
        }
        if stage == Stage::Shadows {
            let some = prepared.painted.iter().filter(|it| it.has_shadow);
            self.draw_runs(pass, some, |it| self.drawers.of(it.kind()).solid(stage));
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
        pass.set_vertex_buffer(0, prepared.places.slice(..));
        let some = prepared.painted.get(some).unwrap_or_default();
        let pipeline = |it: &Painted<'_>| Some(self.drawers.of(it.kind()).painted(stage, it.mix));
        self.draw_runs(pass, some.iter(), pipeline);
    }

    /// A number that changes with the light that bounces in a region of a flat level.
    pub(crate) fn mark_flat(
        &self,
        (frame, prepared): (&Frame, &Prepared<'_>),
        region: &Region,
    ) -> u64 {
        let mut hasher = DefaultHasher::new();
        region.mark(&mut hasher);
        let Frame { sun, sky, .. } = frame;
        let sky =
            sky.as_ref().map(|it| [it.top, it.horizon, it.ground].map(|it| it.map(f32::to_bits)));
        let sun = [sun.direction, sun.color, sun.ambient].map(|it| it.map(f32::to_bits));
        (sun, sky).hash(&mut hasher);
        let outer = region.outer();
        let place = |item: &Item| Vec3::from(item.position).truncate();
        let lamps = frame.lamps.iter();
        let lamps: Vec<_> =
            lamps.filter(|it| outer.touches(place(&it.item), it.lamp.reach)).collect();
        for it in &lamps {
            let numbers = [it.lamp.reach, it.lamp.softness].map(f32::to_bits);
            (item_bytes(&it.item), it.lamp.color.map(f32::to_bits), numbers).hash(&mut hasher);
            it.lamp.flat_shadows.hash(&mut hasher);
        }
        // What stops the light counts where it is seen and where it shades, and the rest if it is lit.
        let counts = |item: &Item, blocks: bool, sheet: &LoadedSheet| {
            let (at, half) = (place(item), Vec3::from(item.size).truncate().length() / 2.0);
            let shades = |it: &&PlacedLamp| at.distance(place(&it.item)) <= it.lamp.reach + half;
            if blocks {
                return outer.touches(at, half) || lamps.iter().any(shades);
            }
            (sheet.sheet.lit || sheet.sheet.volume > 0.0 || sheet.sheet.relief.is_some())
                && region.touches(at, half)
        };
        for it in &frame.sprites {
            let Some((sheet, cell)) = self.cell_of(it, frame.tick) else { continue };
            if counts(&it.item, it.blocks_light, sheet) {
                (&it.sprite.sheet, cell, it.sprite.flipped, it.blocks_light).hash(&mut hasher);
                (item_bytes(&it.item), paint_mark(&it.paint)).hash(&mut hasher);
            }
        }
        for (it, version) in frame.maps.iter().zip(&prepared.versions) {
            let map = self.maps.get(&it.map);
            let Some(sheet) = map.and_then(|map| self.sheets.get(&map.sheet)) else { continue };
            if counts(&it.item, it.blocks_light, sheet) {
                let cells = sheet.sheet.animations.values().map(|it| it.cell_after(frame.tick));
                (&it.map, cells.collect::<Vec<_>>(), it.blocks_light).hash(&mut hasher);
                (item_bytes(&it.item), paint_mark(&it.paint)).hash(&mut hasher);
                version.hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// Draws all of a flat level that `stage` wants, for the light that bounces in it. The first group of
    /// bindings is already there.
    pub(crate) fn draw_all(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
    ) {
        self.draw(pass, stage, prepared);
        self.draw_painted(pass, stage, (prepared, 0..prepared.painted.len()));
    }

    /// Draws things in their order, those that follow each other and bind the same at once.
    fn draw_runs<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        some: impl Iterator<Item = &'a Painted<'a>>,
        pipeline_of: impl Fn(&Painted<'_>) -> Option<&'a LatePipeline>,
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
            let Some(pipeline) = pipeline_of(first) else { continue };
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
    fn kind(&self) -> Kind {
        Kind { is_smooth: self.batch.is_smooth, has_tiles: self.batch.tiles.is_some() }
    }

    /// Whether both can be drawn at once.
    fn goes_with(&self, other: &Self) -> bool {
        self.mix == other.mix
            && self.batch.is_smooth == other.batch.is_smooth
            && std::ptr::eq(self.batch.sheet, other.batch.sheet)
            && self.batch.tiles.is_none()
            && other.batch.tiles.is_none()
    }
}

impl<'a> Placed<'a> {
    /// Whether it hides everything behind it and goes in any order.
    fn is_solid(&self) -> bool {
        self.thick.is_some() || !self.sheet.sheet.smooth && self.paint.is_default()
    }

    /// Takes its tiles.
    fn batch(&mut self, places: Range<u32>) -> Batch<'a> {
        let is_smooth = self.sheet.sheet.smooth;
        let bodies = self.sheet.bodies.as_ref().zip(self.thick);
        let body = bodies.map(|(bodies, cell)| (&bodies.corners, bodies.of_cell(cell)));
        Batch { sheet: &self.sheet.bindings, tiles: self.tiles.take(), places, is_smooth, body }
    }
}

/// So that most of what is hidden is never painted. The picture is the same, because each one looks
/// straight at the camera; when some does not, all stay as they came.
fn put_nearest_first(frame: &Frame, group: &mut [Placed<'_>]) {
    let ahead = Vec3::from(frame.camera.target) - Vec3::from(frame.camera.position);
    let is_across = |side: Vec3| side.dot(ahead).abs() <= f32::EPSILON * ahead.length();
    let faces = |item: &Item| {
        let turn = Quat::from_array(item.rotation);
        is_across(turn * Vec3::X) && is_across(turn * Vec3::Y)
    };
    if group.iter().all(|it| faces(it.item)) {
        let away = |it: &Placed<'_>| frame.distance(it.item.position);
        group.sort_by(|one, other| away(one).total_cmp(&away(other)));
    }
}

/// Where an image goes, as the shader's vertex attributes expect it.
struct Place([f32; NUMBERS]);

impl Place {
    /// `blocks` has the number that it has in the flat shadows, and how many metres the light goes
    /// into it.
    fn new(
        item: &Item,
        grid: Option<&Grid>,
        cell: f32,
        is_flipped: bool,
        [number, deep]: [f32; 2],
        paint: &Paint,
    ) -> Self {
        let turn = Quat::from_array(item.rotation);
        let [width, height, thickness] = item.size;
        let [x, y, z] = item.position;
        let [right_x, right_y, right_z] = (turn * Vec3::X * width).to_array();
        let [up_x, up_y, up_z] = (turn * Vec3::Y * height).to_array();
        let [red, green, blue] = item.color;
        let offset = grid.map_or(Vec3::ZERO, |grid| grid.offset_of(item));
        let flip = f32::from(u8::from(is_flipped));
        let [opacity, mix] = paint_numbers(paint);
        Self([
            x, y, z, right_x, right_y, right_z, up_x, up_y, up_z, red, green, blue, cell, offset.x,
            offset.y, flip, number, deep, opacity, mix, thickness,
        ])
    }
}

fn paint_mark(paint: &Paint) -> ([u32; 2], i64) {
    (paint_numbers(paint).map(f32::to_bits), i64::from(paint.layer))
}

fn bind_tiles(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    (tiles, dug): (&wgpu::TextureView, &wgpu::TextureView),
    (cells, rim): (&[u32], [f32; 4]),
) -> wgpu::BindGroup {
    let cells = cells.iter().copied().chain(std::iter::repeat(0)).take(CELLS);
    let cells = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("cells"),
        contents: &cells
            .chain(rim.map(f32::to_bits))
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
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
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(dug) },
        ],
    })
}
