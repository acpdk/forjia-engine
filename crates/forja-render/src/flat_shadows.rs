//! The shadows of a flat level: what stops the light of each lamp across x and y, whatever its z.
//!
//! For each lamp the processor keeps how far the nearest edge is in 4,096 directions. So it needs no
//! passes of the graphics card, and it is the same everywhere.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::RangeInclusive;
use std::sync::Arc;

use forja_schema::{GroundLine, TileChanges, TileMap};
use glam::{Quat, Vec2, Vec3, Vec3Swizzles};

use crate::frame::to_bytes;
use crate::grid::Grid;
use crate::lamps::{MAX_LAMPS, reach_from};
use crate::outlines::{Outline, Outlines};
use crate::paints::casts_shadow;
use crate::{Art, Frame, Item, PlacedLamp};

/// Sides of the square that the light of a lamp is cut in.
const FACES: usize = 4;
/// Directions in each side, as in `light.wgsl`.
const SIDE: usize = 1_024;
const DIRECTIONS: usize = FACES * SIDE;
/// Directions that share the number that says whether to look for a soft edge, as in `light.wgsl`.
const COARSE: usize = 16;
/// How many times the directions are joined two by two for a soft edge, as in `light.wgsl`.
const LEVELS: u32 = 7;
/// Nothing closer to a lamp stops its light, in metres.
const NEAREST: f32 = 0.001;
/// Tiles along each side of the parts in which the edges of a map are found.
const PART: usize = 16;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Float;
const BYTES_PER_PLACE: usize = 8;

/// 1 divided by how far the nearest edge is along the axis of its side, and the number of what has it.
type Place = [f32; 2];
/// From corner to corner. The light comes to it from the left hand of who walks it, with y up.
type Edge = [Vec2; 2];

/// The drawings and maps that may stop the light, and the last shadows.
#[derive(Default)]
pub(crate) struct FlatShadows {
    sheets: BTreeMap<String, Outlines>,
    maps: BTreeMap<String, LoadedMap>,
    texture: RefCell<Option<wgpu::Texture>>,
}

/// The shadows of one picture.
#[derive(Clone, Default)]
pub(crate) struct FlatMaps {
    /// Nothing without lamps that ask for them.
    pub(crate) view: Option<wgpu::TextureView>,
    /// For each lamp of the frame, 1 plus its row in `view`, or 0 without any.
    pub(crate) rows: Vec<f32>,
    /// Changes when they do.
    pub(crate) mark: u64,
}

struct LoadedMap {
    sheet: String,
    map: TileMap,
    /// 1 plus the place of each animation in the sheet.
    numbers: BTreeMap<String, usize>,
    first: MapEdges,
    /// Those of the entities whose tiles the rules changed.
    changed: RefCell<Vec<Changed>>,
    /// The parts of the map that some entities have, such as the pieces that fell.
    windows: RefCell<BTreeMap<[u16; 4], LoadedMap>>,
    is_window: bool,
}

struct Changed {
    changes: TileChanges,
    edges: MapEdges,
    /// Whether the last picture had it.
    is_used: bool,
}

/// The tiles of an entity with a map.
#[derive(Clone)]
struct MapEdges {
    columns: usize,
    rows: usize,
    /// 0 for an empty tile, or 1 plus the place of its animation in the sheet.
    tiles: Vec<usize>,
    /// Those that are only partly there, by row and column.
    dug: BTreeMap<(usize, usize), GroundLine>,
    found: RefCell<Found>,
}

/// The edges of the parts of a map that a lamp has reached.
#[derive(Clone, Default)]
struct Found {
    /// The one of each animation, as they were found.
    outlines: Vec<Arc<Outline>>,
    parts: BTreeMap<(usize, usize), Arc<Vec<[Vec2; 2]>>>,
}

/// Where a drawing is, seen from the front: a corner and two sides.
#[derive(Clone, Copy)]
struct Flat {
    corner: Vec2,
    right: Vec2,
    down: Vec2,
}

impl FlatShadows {
    pub(crate) fn load(&mut self, art: &Art) {
        self.sheets =
            art.sheets.iter().map(|(name, it)| (name.clone(), Outlines::new(it))).collect();
        let maps = art.maps.iter().filter_map(|(name, map)| {
            let sheet = self.sheets.get(&map.sheet)?;
            Some((name.clone(), LoadedMap::new(map, sheet)))
        });
        self.maps = maps.collect();
    }

    /// The shadows of the lamps of `frame` that ask for them, of the nearest to the camera if they
    /// are too many.
    pub(crate) fn update(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        frame: &Frame,
        grid: Option<&Grid>,
    ) -> FlatMaps {
        let asked = frame.lamps.iter().enumerate().filter(|(_, it)| it.lamp.flat_shadows);
        let mut asked: Vec<(usize, &PlacedLamp)> = asked.collect();
        let eye = Vec3::from(frame.camera.position);
        asked.sort_by(|(_, a), (_, b)| reach_from(a, eye).total_cmp(&reach_from(b, eye)));
        asked.truncate(MAX_LAMPS);
        let mut rows = vec![0.0; frame.lamps.len()];
        let mut places: Vec<Place> = Vec::new();
        self.maps.values().for_each(LoadedMap::begin);
        for (index, lamp) in asked {
            if let Some(row) = rows.get_mut(index) {
                *row = places.len() as f32 / DIRECTIONS as f32 + 1.0;
            }
            let seen = self.seen_from(lamp, frame, grid);
            let coarse = coarse(&seen, lamp.lamp.softness);
            let soft = (lamp.lamp.softness > 0.0).then(|| joined(&seen));
            places.extend(seen);
            places.extend(coarse);
            places.extend(soft.into_iter().flatten().flatten());
        }
        self.maps.values().for_each(LoadedMap::end);
        let bytes = to_bytes(places.as_flattened());
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        let view = Some(self.upload(device, queue, &bytes));
        FlatMaps { view, rows, mark: hasher.finish() }
    }

    fn upload(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bytes: &[u8],
    ) -> wgpu::TextureView {
        let bytes_per_row = DIRECTIONS.saturating_mul(BYTES_PER_PLACE);
        let rows = bytes.len().checked_div(bytes_per_row).unwrap_or(0);
        let rows = u32::try_from(rows).unwrap_or(1);
        let mut kept = self.texture.borrow_mut();
        let old = kept.take().filter(|it| it.height() >= rows);
        // Twice as many as needed at most, so that a new lamp seldom needs another one.
        let texture = old.unwrap_or_else(|| create(device, rows.next_power_of_two()));
        let size = wgpu::Extent3d { height: rows, ..texture.size() };
        let bytes_per_row = u32::try_from(bytes_per_row).ok();
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
        queue.write_texture(texture.as_image_copy(), bytes, layout, size);
        kept.insert(texture).create_view(&Default::default())
    }

    /// What is nearest to a lamp in each direction.
    fn seen_from(
        &self,
        PlacedLamp { lamp, item: at }: &PlacedLamp,
        frame: &Frame,
        grid: Option<&Grid>,
    ) -> Vec<Place> {
        let light = Vec3::from(at.position).xy();
        let mut seen = vec![[0.0; 2]; DIRECTIONS];
        for (number, placed) in (1_u32..).zip(&frame.sprites) {
            let half = Vec3::from(placed.item.size).xy().length() / 2.0;
            let away = Vec3::from(placed.item.position).xy().distance(light);
            if !placed.blocks_light || !casts_shadow(&placed.paint) || away > lamp.reach + half {
                continue;
            }
            let sprite = &placed.sprite;
            let Some(outlines) = self.sheets.get(&sprite.sheet) else { continue };
            let animation = outlines.sheet.animations.get(&sprite.animation);
            let ticks = frame.tick.saturating_sub(sprite.start);
            let Some(cell) = animation.and_then(|it| it.cell_after(ticks)) else { continue };
            let flat = Flat::new(&placed.item, grid, sprite.flipped);
            for edge in &outlines.of_cell(cell).edges {
                add(&mut seen, flat.edge(*edge, light), lamp.reach, number as f32);
            }
        }
        let first = number_of_map(frame, 0);
        for (number, placed) in (first..).zip(&frame.maps) {
            let is_there = placed.blocks_light && casts_shadow(&placed.paint);
            let map = self.maps.get(&placed.map).filter(|_| is_there);
            let Some((map, outlines)) = map.and_then(|it| Some((it, self.sheets.get(&it.sheet)?)))
            else {
                continue;
            };
            let flat = Flat::new(&placed.item, grid, false);
            map.look_at(&placed.map, &placed.changes, |map| {
                let tile = flat.tile(map.columns, map.rows);
                map.look(outlines, frame.tick);
                for part in map.parts_near(tile, light, lamp.reach) {
                    for edge in part.iter() {
                        add(&mut seen, tile.edge(*edge, light), lamp.reach, number as f32);
                    }
                }
            });
        }
        seen
    }
}

/// The number that a map has in the shadows. Those of the sprites go before, from 1.
pub(crate) fn number_of_map(frame: &Frame, index: usize) -> u32 {
    let number = frame.sprites.len().saturating_add(index).saturating_add(1);
    u32::try_from(number).unwrap_or(u32::MAX)
}

pub(crate) fn create(device: &wgpu::Device, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("flat shadows"),
        size: wgpu::Extent3d { width: DIRECTIONS as u32, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl LoadedMap {
    fn new(map: &TileMap, outlines: &Outlines) -> Self {
        Self::of(map, outlines.sheet.animations.keys().cloned().zip(1..).collect())
    }

    fn of(map: &TileMap, numbers: BTreeMap<String, usize>) -> Self {
        let (columns, rows) = map.size();
        let mut tiles = vec![0; columns.saturating_mul(rows)];
        for (column, row, animation) in map.tiles() {
            let place = row.saturating_mul(columns).saturating_add(column);
            if let (Some(tile), Some(number)) = (tiles.get_mut(place), numbers.get(animation)) {
                *tile = *number;
            }
        }
        let first =
            MapEdges { columns, rows, tiles, dug: BTreeMap::new(), found: RefCell::default() };
        let (sheet, map) = (map.sheet.clone(), map.clone());
        let changed = RefCell::default();
        Self { sheet, map, numbers, first, changed, windows: RefCell::default(), is_window: false }
    }

    /// Before a picture, nobody has used anything.
    fn begin(&self) {
        self.changed.borrow_mut().iter_mut().for_each(|it| it.is_used = false);
        self.windows.borrow().values().for_each(Self::begin);
    }

    /// Forgets what the picture did not use.
    fn end(&self) {
        self.changed.borrow_mut().retain(|it| it.is_used);
        let mut windows = self.windows.borrow_mut();
        windows.values().for_each(Self::end);
        windows.retain(|_, it| !it.changed.borrow().is_empty());
    }

    /// Looks at the tiles of an entity with these changes. `name` is the one of the map.
    fn look_at<T>(
        &self,
        name: &str,
        changes: &TileChanges,
        look: impl FnOnce(&MapEdges) -> T,
    ) -> T {
        if changes.is_first(name) {
            return look(&self.first);
        }
        if let Some(window) = changes.window().filter(|_| !self.is_window) {
            let mut windows = self.windows.borrow_mut();
            let part = windows.entry(window).or_insert_with(|| Self {
                is_window: true,
                ..Self::of(&changes.seen(&self.map), self.numbers.clone())
            });
            return part.look_at(name, changes, look);
        }
        let mut changed = self.changed.borrow_mut();
        let is_same = |it: &&mut Changed| it.changes.differences(changes, name).is_empty();
        if let Some(same) = changed.iter_mut().find(is_same) {
            same.is_used = true;
            return look(&same.edges);
        }
        // Most changes are of a few tiles since the last picture.
        let olds = changed.iter().enumerate().filter(|(_, it)| !it.is_used);
        let old = olds.min_by_key(|(_, it)| it.changes.differences(changes, name).len());
        let old = old.map(|(at, _)| at).map(|at| changed.swap_remove(at));
        let (before, mut edges) = old.map_or_else(
            || (TileChanges::default(), self.first.clone()),
            |it| (it.changes, it.edges),
        );
        for (column, row) in before.differences(changes, name) {
            let tile = changes.tile(name, &self.map, column, row);
            let animation = tile.and_then(|it| self.map.animation(it));
            let number = animation.and_then(|it| self.numbers.get(it)).copied();
            edges.change(column, row, number.unwrap_or_default());
            let line = changes.dug_tile(name, &self.map, column, row).map(|it| it.line());
            match line {
                Some(line) => drop(edges.dug.insert((row, column), line)),
                None => drop(edges.dug.remove(&(row, column))),
            }
        }
        let found = look(&edges);
        changed.push(Changed { changes: changes.clone(), edges, is_used: true });
        found
    }
}

impl MapEdges {
    /// Changes a tile, and forgets the edges of the parts that it may touch.
    fn change(&mut self, column: usize, row: usize, number: usize) {
        let place = row.saturating_mul(self.columns).saturating_add(column);
        if let Some(tile) = self.tiles.get_mut(place) {
            *tile = number;
        }
        let around = |at: usize| [at.saturating_sub(1) / PART, at.saturating_add(1) / PART];
        let parts = &mut self.found.get_mut().parts;
        for (column, row) in
            around(row).into_iter().flat_map(|row| around(column).map(|it| (it, row)))
        {
            parts.remove(&(column, row));
        }
    }

    /// Forgets the edges if a tile that moves has others now.
    fn look(&self, outlines: &Outlines, tick: u64) {
        let animations = outlines.sheet.animations.values();
        let cells = animations.map(|it| it.cell_after(tick).unwrap_or_default());
        let now: Vec<_> = cells.map(|cell| outlines.of_cell(cell)).collect();
        let mut found = self.found.borrow_mut();
        if found.outlines != now {
            *found = Found { outlines: now, parts: BTreeMap::new() };
        }
    }

    /// The edges, in tiles, of the parts that a light may reach.
    fn parts_near(&self, tile: Flat, light: Vec2, reach: f32) -> Vec<Arc<Vec<[Vec2; 2]>>> {
        let Some((middle, around)) = tile.square_around(light, reach) else { return Vec::new() };
        let parts = |middle: f32, around: f32, count: usize| -> Option<RangeInclusive<usize>> {
            let (low, high) = (middle - around, middle + around);
            let is_near = high >= 0.0 && low <= count as f32;
            // Conversions stay within the range of the number.
            let last = count.saturating_sub(1);
            is_near.then(|| (low as usize).min(last) / PART..=(high as usize).min(last) / PART)
        };
        let columns = parts(middle.x, around.x, self.columns);
        let rows = parts(middle.y, around.y, self.rows);
        let Some((columns, rows)) = columns.zip(rows) else { return Vec::new() };
        let mut found = self.found.borrow_mut();
        let Found { outlines, parts } = &mut *found;
        let places = rows.flat_map(|row| columns.clone().map(move |column| (column, row)));
        places
            .map(|at| {
                parts.entry(at).or_insert_with(|| Arc::new(self.edges_of(at, outlines))).clone()
            })
            .collect()
    }

    fn outline_at<'a>(
        &self,
        outlines: &'a [Arc<Outline>],
        column: Option<usize>,
        row: Option<usize>,
    ) -> Option<&'a Outline> {
        let column = column.filter(|it| *it < self.columns)?;
        let place = row?.saturating_mul(self.columns).saturating_add(column);
        outlines.get(self.tiles.get(place)?.checked_sub(1)?).map(|it| &**it)
    }

    /// The edges of a part, without those between two tiles that are closed there.
    fn edges_of(&self, (part, row): (usize, usize), outlines: &[Arc<Outline>]) -> Vec<Edge> {
        let range = |part: usize, count: usize| {
            let start = part.saturating_mul(PART);
            start..start.saturating_add(PART).min(count)
        };
        let (columns, rows) = (range(part, self.columns), range(row, self.rows));
        let mut edges = Vec::new();
        // Whole sides of tiles, by side and line, to join those that follow each other.
        let mut sides: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (row, column) in rows.flat_map(|row| columns.clone().map(move |it| (row, it))) {
            let Some(outline) = self.outline_at(outlines, Some(column), Some(row)) else {
                continue;
            };
            let beside = [
                (Some(column), row.checked_sub(1)),
                (column.checked_add(1), Some(row)),
                (Some(column), row.checked_add(1)),
                (column.checked_sub(1), Some(row)),
            ];
            let are_hidden: [bool; 4] = std::array::from_fn(|side| {
                let (column, row) = beside.get(side).copied().unwrap_or_default();
                if row.zip(column).is_some_and(|it| self.dug.contains_key(&it)) {
                    return true;
                }
                let other = self.outline_at(outlines, column, row);
                let facing = side.saturating_add(2) % 4;
                other.is_some_and(|it| it.is_closed.get(facing).copied().unwrap_or_default())
            });
            let corner = Vec2::new(column as f32, row as f32);
            if let Some(line) = self.dug.get(&(row, column)) {
                let sides = line.sides.iter().zip(are_hidden).filter(|(_, is_hidden)| !is_hidden);
                let left = line.inside.iter().chain(sides.flat_map(|(side, _)| side));
                edges.extend(left.map(|edge| edge.map(|it| corner + Vec2::from(it))));
                continue;
            }
            for edge in &outline.edges {
                match side_of(edge) {
                    Some((side, _)) if are_hidden.get(side).copied().unwrap_or_default() => {}
                    Some((side, true)) => {
                        let (line, along) =
                            if side % 2 == 0 { (row, column) } else { (column, row) };
                        sides.entry((side, line)).or_default().push(along);
                    }
                    _ => edges.push(edge.map(|it| corner + it)),
                }
            }
        }
        for ((side, line), along) in sides {
            // Tiles are visited in order, so each line is too.
            for run in along.chunk_by(|a, b| a.checked_add(1) == Some(*b)) {
                let (Some(first), Some(last)) = (run.first(), run.last()) else { continue };
                let (start, end) = (*first as f32, *last as f32 + 1.0);
                let line = line as f32;
                edges.push(match side {
                    0 => [Vec2::new(start, line), Vec2::new(end, line)],
                    1 => [Vec2::new(line + 1.0, start), Vec2::new(line + 1.0, end)],
                    2 => [Vec2::new(end, line + 1.0), Vec2::new(start, line + 1.0)],
                    _ => [Vec2::new(line, end), Vec2::new(line, start)],
                });
            }
        }
        edges
    }
}

/// The side of a cell where an edge lies, from the top to the right, and whether it is all of it.
fn side_of([a, b]: &Edge) -> Option<(usize, bool)> {
    let is_whole = a.distance_squared(*b) >= 1.0;
    let side = if a.y == b.y {
        [(0.0, 0), (1.0, 2)].into_iter().find(|(line, _)| *line == a.y)?.1
    } else if a.x == b.x {
        [(1.0, 1), (0.0, 3)].into_iter().find(|(line, _)| *line == a.x)?.1
    } else {
        return None;
    };
    Some((side, is_whole))
}

impl Flat {
    fn new(item: &Item, grid: Option<&Grid>, is_flipped: bool) -> Self {
        let turn = Quat::from_array(item.rotation);
        let [width, height, _] = item.size;
        let middle = Vec3::from(item.position) + grid.map_or(Vec3::ZERO, |it| it.step_of(item));
        let (right, down) = ((turn * Vec3::X * width).xy(), (turn * Vec3::NEG_Y * height).xy());
        let right = if is_flipped { -right } else { right };
        Self { corner: middle.xy() - (right + down) / 2.0, right, down }
    }

    /// The first tile of a map of this size.
    fn tile(self, columns: usize, rows: usize) -> Self {
        let (columns, rows) = (columns.max(1) as f32, rows.max(1) as f32);
        Self { right: self.right / columns, down: self.down / rows, ..self }
    }

    /// An edge of the drawing in metres, seen from `light`.
    fn edge(self, edge: Edge, light: Vec2) -> Edge {
        let [a, b] = edge.map(|it| self.corner + self.right * it.x + self.down * it.y - light);
        // Seen from behind, left and right change places.
        if self.right.perp_dot(self.down) > 0.0 { [b, a] } else { [a, b] }
    }

    /// What is `reach` metres or less from a point, in the units of the drawing: its middle and how
    /// far it goes. Nothing for one that is seen from its side.
    fn square_around(self, point: Vec2, reach: f32) -> Option<(Vec2, Vec2)> {
        let area = self.right.perp_dot(self.down);
        let away = point - self.corner;
        let middle = Vec2::new(away.perp_dot(self.down), self.right.perp_dot(away)) / area;
        let around = Vec2::new(self.down.length(), self.right.length()) * reach / area.abs();
        (middle.is_finite() && around.is_finite()).then_some((middle, around))
    }
}

/// Writes in `seen` where an edge is nearer than what there was.
fn add(seen: &mut [Place], [a, b]: Edge, reach: f32, number: f32) {
    // The light goes out through the back of things, so a lamp lights from inside of one.
    let line = b - a;
    let is_far = a.length().min(b.length()) - line.length() > reach;
    if is_far || line.perp_dot(-a) <= 0.0 {
        return;
    }
    for (face, seen) in seen.chunks_mut(SIDE).enumerate() {
        // How far each end is along the axis of the side, and to its left.
        let [a, b] = [a, b].map(|it| match face {
            0 => it,
            1 => Vec2::new(it.y, -it.x),
            2 => -it,
            _ => Vec2::new(-it.y, it.x),
        });
        let (mut start, mut end) = (0.0_f32, 1.0_f32);
        let limits =
            [(a.x - a.y, b.x - b.y), (a.x + a.y, b.x + b.y), (a.x - NEAREST, b.x - NEAREST)];
        for (at_a, at_b) in limits {
            if at_a < 0.0 && at_b < 0.0 {
                end = -1.0;
            } else if at_a < 0.0 {
                start = start.max(at_a / (at_a - at_b));
            } else if at_b < 0.0 {
                end = end.min(at_a / (at_a - at_b));
            }
        }
        if start >= end {
            continue;
        }
        let [from, to] = [start, end].map(|share| {
            let end = a + (b - a) * share;
            Vec2::new(end.y / end.x, 1.0 / end.x)
        });
        // The light is at the left hand, so the edge goes to the right as seen from there.
        let (from, to) = if from.x < to.x { (from, to) } else { (to, from) };
        let place = |side: f32| ((side * 0.5 + 0.5) * SIDE as f32 - 0.5).ceil().max(0.0) as usize;
        let (first, last) = (place(from.x), place(to.x).min(SIDE));
        // Across the side, what is divided by the distance changes in a straight line.
        let slope = (to.y - from.y) / (to.x - from.x).max(f32::MIN_POSITIVE);
        for (index, place) in seen.iter_mut().enumerate().take(last).skip(first) {
            let side = (index as f32 + 0.5) * 2.0 / SIDE as f32 - 1.0;
            let near = from.y + slope * (side - from.x);
            let [nearest, _] = place;
            if near > *nearest {
                *place = [near, number];
            }
        }
    }
}

/// Edges that are about as far, in some directions that follow each other.
#[derive(Clone, Copy, Default)]
struct Joined {
    near: f32,
    /// The share of the directions that they take.
    share: f32,
    number: f32,
}

/// Two rows for the soft edges: the directions joined two by two, then those pairs, and so on. The first
/// row has the nearest edges of each group, and the second those that are more than twice as far.
/// Each number is that of what has most of them, plus half their share.
fn joined(seen: &[Place]) -> [Vec<Place>; 2] {
    let mut rows = [Vec::with_capacity(DIRECTIONS), Vec::with_capacity(DIRECTIONS)];
    let whole = |[near, number]: &Place| {
        let share = if *near > 0.0 { 1.0 } else { 0.0 };
        [Joined { near: *near, share, number: *number }, Joined::default()]
    };
    let mut groups: Vec<[Joined; 2]> = seen.iter().map(whole).collect();
    for _ in 0..LEVELS {
        groups = groups.as_chunks::<2>().0.iter().map(|[a, b]| join(a, b)).collect();
        for group in &groups {
            for (row, it) in rows.iter_mut().zip(group) {
                row.push([it.near, it.number + it.share / 2.0]);
            }
        }
    }
    rows.iter_mut().for_each(|row| row.resize(DIRECTIONS, [0.0; 2]));
    rows
}

fn join(a: &[Joined; 2], b: &[Joined; 2]) -> [Joined; 2] {
    let all = || a.iter().chain(b).filter(|it| it.share > 0.0);
    let nearest = all().map(|it| it.near).fold(0.0, f32::max);
    [true, false].map(|is_near| {
        let these = || all().filter(|it| (it.near * 2.0 >= nearest) == is_near);
        let share: f32 = these().map(|it| it.share).sum();
        let most = these().max_by(|a, b| a.share.total_cmp(&b.share));
        most.map_or(Joined::default(), |most| Joined {
            near: these().map(|it| it.near * it.share).sum::<f32>() / share,
            share: share / 2.0,
            number: most.number,
        })
    })
}

/// For each few directions, the nearest edge whose soft shadow may reach there: a row that says where
/// there is no need to look.
fn coarse(seen: &[Place], softness: f32) -> Vec<Place> {
    let count = DIRECTIONS / COARSE;
    let mut nearest = vec![[0.0_f32; 2]; DIRECTIONS];
    for (index, [near, _]) in seen.iter().enumerate().filter(|(_, [near, _])| *near > 0.0) {
        // `softness` is a width, and the shadow goes half of it to each side at most.
        let around = (softness * near * SIDE as f32 / 2.0).min(SIDE as f32) as usize;
        let around = around.saturating_add(COARSE);
        let first = index.saturating_add(DIRECTIONS).saturating_sub(around) / COARSE;
        let last = index.saturating_add(DIRECTIONS).saturating_add(around) / COARSE;
        for group in first..=last {
            if let Some([most, _]) = nearest.get_mut(group % count) {
                *most = most.max(*near);
            }
        }
    }
    nearest
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use forja_assets::Texture;
    use forja_schema::{Animation, Camera, Lamp, Paint, Projection, Shape, Sheet};

    use super::*;
    use crate::{PlacedMap, SheetArt};

    /// A map of `rows` whose `#` are full, whose `=` are full only below, and whose `~` are full in
    /// ticks 0 to 9 and empty in the next 10.
    fn art(rows: &[&str]) -> Art {
        // Three cells side by side: full, full below, and empty.
        let opaque = |x: usize, y: usize| x / 4 == 0 || (x / 4 == 1 && y >= 2);
        let pixels = (0..4).flat_map(|y| (0..12).map(move |x| (x, y)));
        let rgba = pixels.flat_map(|(x, y)| [255, 255, 255, if opaque(x, y) { 255 } else { 0 }]);
        let moves = |cells: &[u32]| Animation { cells: cells.to_vec(), ticks: 10, once: false };
        let animations = [("full", moves(&[0])), ("low", moves(&[1])), ("blinks", moves(&[0, 2]))];
        let sheet = Sheet {
            image: "a.png".to_string(),
            relief: None,
            smooth: false,
            thick: false,
            volume: 0.0,
            lit: true,
            cell: [4, 4],
            animations: animations.map(|(name, it)| (name.to_string(), it)).into(),
        };
        let image = Texture { width: 12, height: 4, rgba: rgba.collect() };
        let legend = [("#", "full"), ("=", "low"), ("~", "blinks")];
        let map = TileMap {
            sheet: "s".to_string(),
            legend: legend.map(|(letter, name)| (letter.to_string(), name.to_string())).into(),
            rows: rows.iter().map(ToString::to_string).collect(),
            platforms: String::new(),
            rim: None,
        };
        Art {
            sheets: [("s".to_string(), SheetArt { sheet, image, relief: None })].into(),
            maps: [("m".to_string(), map)].into(),
            ..Art::default()
        }
    }

    fn item(position: [f32; 3], [width, height]: [f32; 2]) -> Item {
        let size = [width, height, 0.1];
        let rotation = [0.0, 0.0, 0.0, 1.0];
        Item { id: 0, shape: Shape::Box, position, rotation, size, color: [1.0; 3] }
    }

    fn edges(rows: &[&str], part: (usize, usize)) -> Vec<Edge> {
        let mut shadows = FlatShadows::default();
        shadows.load(&art(rows));
        let map = &shadows.maps["m"].first;
        map.look(&shadows.sheets["s"], 0);
        let found = map.found.borrow();
        map.edges_of(part, &found.outlines)
    }

    #[test]
    fn tiles_side_by_side_are_one_block() {
        let edges_of = |rows: &[&str]| edges(rows, (0, 0));
        assert_eq!(edges_of(&["###", "###"]).len(), 4);
        // Nothing between a full tile and one that is full below, up to where it is.
        assert_eq!(edges_of(&["#.#"]).len(), 8);
        let stairs = edges_of(&["#..", "##.", "###"]);
        assert_eq!(stairs.len(), 8, "{stairs:?}");
        // A block larger than a part has no edge between parts.
        let wide = "#".repeat(PART * 2);
        let rows = vec![&*wide; PART * 2];
        assert_eq!(edges(&rows, (0, 0)).len(), 2);
        // Going around what is opaque, its sides say how large it is.
        let area = |edges: &[Edge]| edges.iter().map(|[a, b]| a.perp_dot(*b) / 2.0).sum::<f32>();
        assert_eq!(area(&stairs), 6.0);
    }

    /// How far the light of a lamp in the middle goes to the right, up, to the left and down.
    fn around(rows: &[&str], position: [f32; 3], tick: u64) -> [f32; 4] {
        let mut shadows = FlatShadows::default();
        shadows.load(&art(rows));
        let projection = Projection::Orthographic { height: 9.0 };
        let camera = Camera { position: [0.0, 0.0, 9.0], target: [0.0; 3], projection };
        let mut frame = Frame::new(camera, [0.0; 3]);
        let size = [rows[0].len() as f32, rows.len() as f32];
        let (item_of_map, map) = (item(position, size), "m".to_string());
        let paint = Paint::default();
        let changes = TileChanges::default();
        frame.maps = vec![PlacedMap { map, changes, item: item_of_map, paint, blocks_light: true }];
        frame.tick = tick;
        let lamp = Lamp { reach: 20.0, flat_shadows: true, ..Lamp::default() };
        let lamp = PlacedLamp { lamp, item: item([0.0; 3], [1.0; 2]) };
        let seen = shadows.seen_from(&lamp, &frame, None);
        std::array::from_fn(|face| {
            let [near, number] = seen[face * SIDE + SIDE / 2];
            assert_eq!(number > 0.0, near > 0.0);
            1.0 / near
        })
    }

    #[test]
    fn the_light_goes_up_to_the_nearest_edge_that_looks_at_the_lamp() {
        let open = f32::INFINITY;
        let near = |found: [f32; 4], expected: [f32; 4]| {
            let is_near = |(a, b): (&f32, &f32)| a == b || (a - b).abs() < 0.001;
            assert!(found.iter().zip(&expected).all(is_near), "{found:?} {expected:?}");
        };
        near(around(&["#"], [3.0, 0.0, 5.0], 0), [2.5, open, open, open]);
        near(around(&["#"], [0.0, -3.0, 0.0], 0), [open, open, open, 2.5]);
        near(around(&["="], [0.0, -3.0, 0.0], 0), [open, open, open, 3.0]);
        near(around(&["...", ".#.", "..."], [0.0; 3], 0), [open; 4]);
        near(around(&["###", "#.#", "###"], [0.0; 3], 0), [0.5; 4]);
        near(around(&["~.#"], [0.0; 3], 0), [0.5, open, 0.5, open]);
        near(around(&["~.#"], [0.0; 3], 10), [0.5, open, open, open]);
    }

    #[test]
    fn the_light_goes_through_a_tile_that_the_rules_take_away() {
        // Wide enough to have several parts, and tiles on both sides of where two of them meet.
        let wide = "#".repeat(PART * 3);
        let rows = vec![&*wide; PART * 3];
        let art = art(&rows);
        let (map, sheet) = (&art.maps["m"], &art.sheets["s"]);
        let loaded = LoadedMap::new(map, &Outlines::new(sheet));
        let outlines = Outlines::new(sheet);
        let count = PART * 3;
        let all = |edges: &MapEdges| {
            edges.look(&outlines, 0);
            let tile = Flat { corner: Vec2::ZERO, right: Vec2::X, down: Vec2::Y };
            let middle = Vec2::splat(count as f32 / 2.0);
            let parts = edges.parts_near(tile, middle, count as f32);
            parts.iter().flat_map(|it| it.iter().copied()).collect::<Vec<_>>()
        };
        let whole = all(&loaded.first);
        let mut changes = TileChanges::default();
        for (column, row) in [(PART - 1, PART), (PART, PART), (0, 0), (count - 1, PART * 2 - 1)] {
            changes.set(("m", map), (column, row), '.').unwrap();
            let now = loaded.look_at("m", &changes, all);
            // As if the map had always been so.
            let text = |row: usize| (0..count).map(move |column| (column, row));
            let row_of = |row| text(row).map(|(c, r)| changes.tile("m", map, c, r).unwrap());
            let texts: Vec<String> = (0..count).map(|row| row_of(row).collect()).collect();
            let same = TileMap { rows: texts, ..map.clone() };
            assert_eq!(now, all(&LoadedMap::new(&same, &outlines).first), "{column} {row}");
            assert_ne!(now, whole);
            loaded.changed.borrow_mut().iter_mut().for_each(|it| it.is_used = false);
        }
        assert_eq!(loaded.changed.borrow().len(), 1);
        assert_eq!(loaded.look_at("m", &TileChanges::default(), all), whole);
    }

    #[test]
    fn joined_directions_say_how_much_is_hidden() {
        let mut seen = vec![[0.0; 2]; DIRECTIONS];
        seen[..2].fill([0.5, 3.0]);
        seen[2] = [0.1, 4.0];
        let [near, far] = joined(&seen);
        // Pairs, and after them groups of four: half of the directions near, and one far.
        assert_eq!(near[..2], [[0.5, 3.5], [0.1, 4.25]]);
        assert_eq!(near[DIRECTIONS / 2], [0.5, 3.25]);
        assert_eq!(far[DIRECTIONS / 2], [0.1, 4.125]);
        assert_eq!(coarse(&seen, 0.0)[0], [0.5, 0.0]);
        assert_eq!(coarse(&seen, 0.0)[DIRECTIONS / COARSE / 2], [0.0; 2]);
    }
}
