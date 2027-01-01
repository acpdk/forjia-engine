//! The tiles of the maps in the graphics card: which drawing each one shows, and those that the
//! rules changed.

use std::cell::RefCell;
use std::collections::BTreeMap;

use forja_schema::{DugTile, POINTS, Sheet, TileChanges, TileMap};

/// One map of the scene.
pub(crate) struct LoadedMap {
    pub(crate) sheet: String,
    map: TileMap,
    /// The number of each animation of the sheet, from 1.
    numbers: BTreeMap<String, u16>,
    first: Drawn,
    /// One for each entity with other tiles.
    changed: RefCell<Vec<Drawn>>,
    /// The parts of the map that some entities have, such as the pieces that fell.
    windows: RefCell<BTreeMap<[u16; 4], LoadedMap>>,
}

/// The tiles of an entity.
struct Drawn {
    changes: TileChanges,
    /// The number of the animation of each tile, row by row; 0 for an empty one.
    tiles: Vec<u16>,
    texture: wgpu::Texture,
    /// The tiles that are only partly there.
    dug: Dug,
    /// Another one after each change.
    version: u64,
    is_used: bool,
}

/// What to bind for the tiles of an entity.
pub(crate) struct Tiles {
    pub(crate) view: wgpu::TextureView,
    /// How deep the points of the dug tiles are.
    pub(crate) dug: wgpu::TextureView,
    /// As the shader reads it: red, green and blue, and its width in points.
    pub(crate) rim: [f32; 4],
    /// Changes with them.
    pub(crate) version: u64,
}

impl LoadedMap {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        map: &TileMap,
        sheet: &Sheet,
    ) -> Self {
        let numbers = sheet.animations.keys().cloned().zip(1..).collect();
        Self::of((device, queue), map, numbers)
    }

    fn of(
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        map: &TileMap,
        numbers: BTreeMap<String, u16>,
    ) -> Self {
        let (columns, rows) = map.size();
        let mut tiles = vec![0_u16; columns.saturating_mul(rows)];
        for (text, tiles) in map.rows.iter().zip(tiles.chunks_mut(columns.max(1))) {
            for (character, tile) in text.chars().zip(tiles) {
                *tile = number_of(map, &numbers, character);
            }
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tiles"),
            size: wgpu::Extent3d {
                width: as_count(columns),
                height: as_count(rows),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let changes = TileChanges::default();
        let dug = Dug::new(device, 1);
        let first = Drawn { changes, tiles, texture, dug, version: 0, is_used: true };
        let loaded = Self {
            sheet: map.sheet.clone(),
            map: map.clone(),
            numbers,
            first,
            changed: RefCell::default(),
            windows: RefCell::default(),
        };
        loaded.write(queue, &loaded.first, (0, 0), (columns, rows));
        loaded
    }

    /// The tiles of the entities that show this map, called `name`, in the same order.
    pub(crate) fn follow(
        &self,
        card: (&wgpu::Device, &wgpu::Queue),
        name: &str,
        entities: &[&TileChanges],
    ) -> Vec<Tiles> {
        let mut by_window: BTreeMap<Option<[u16; 4]>, Vec<(usize, &TileChanges)>> = BTreeMap::new();
        for (index, changes) in entities.iter().enumerate() {
            by_window.entry(changes.window()).or_default().push((index, changes));
        }
        let mut windows = self.windows.borrow_mut();
        windows.retain(|window, _| by_window.contains_key(&Some(*window)));
        let mut found = Vec::new();
        for (window, some) in by_window {
            let (places, some): (Vec<usize>, Vec<&TileChanges>) = some.into_iter().unzip();
            let tiles = match (window, some.first()) {
                (Some(window), Some(first)) => windows
                    .entry(window)
                    .or_insert_with(|| Self::of(card, &first.seen(&self.map), self.numbers.clone()))
                    .follow_same(card, name, &some),
                _ => self.follow_same(card, name, &some),
            };
            found.extend(places.into_iter().zip(tiles));
        }
        found.sort_by_key(|it| it.0);
        found.into_iter().map(|it| it.1).collect()
    }

    /// The same for entities that all have the same part of the map.
    fn follow_same(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        name: &str,
        entities: &[&TileChanges],
    ) -> Vec<Tiles> {
        let mut changed = self.changed.borrow_mut();
        changed.iter_mut().for_each(|drawn| drawn.is_used = false);
        let mut found: Vec<Option<Tiles>> = entities
            .iter()
            .map(|changes| {
                if changes.is_first(name) {
                    return Some(self.first.bind(&self.map));
                }
                let is_same = |it: &&mut Drawn| it.changes.differences(changes, name).is_empty();
                let same = changed.iter_mut().find(is_same)?;
                same.is_used = true;
                Some(same.bind(&self.map))
            })
            .collect();
        // Those that changed since the last picture, over the ones that nobody has any more.
        for (tiles, changes) in found.iter_mut().zip(entities).filter(|(it, _)| it.is_none()) {
            let old = changed.iter().position(|it| !it.is_used);
            let old = old.map(|at| changed.swap_remove(at));
            let mut drawn = old.unwrap_or_else(|| self.copy_first(device, queue));
            self.change((device, queue), name, &mut drawn, changes);
            *tiles = Some(drawn.bind(&self.map));
            changed.push(drawn);
        }
        changed.retain(|it| it.is_used);
        found.into_iter().flatten().collect()
    }

    fn copy_first(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Drawn {
        let old = &self.first.texture;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("changed tiles"),
            size: old.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: old.dimension(),
            format: old.format(),
            usage: old.usage(),
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let changes = TileChanges::default();
        let tiles = self.first.tiles.clone();
        let dug = Dug::new(device, 1);
        let copy = Drawn { changes, tiles, texture, dug, version: 0, is_used: true };
        self.write(queue, &copy, (0, 0), self.map.size());
        copy
    }

    /// Writes only the tiles that are different.
    fn change(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        name: &str,
        drawn: &mut Drawn,
        changes: &TileChanges,
    ) {
        let (columns, _) = self.map.size();
        // The first column to write of each row and the one after the last.
        let mut spans: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for (column, row) in drawn.changes.differences(changes, name) {
            let place = row.saturating_mul(columns).saturating_add(column);
            drawn.dug.set((device, queue), place, changes.dug_tile(name, &self.map, column, row));
            let tile = changes.tile(name, &self.map, column, row);
            let Some((old, tile)) = drawn.tiles.get_mut(place).zip(tile) else { continue };
            *old = number_of(&self.map, &self.numbers, tile);
            let next = column.saturating_add(1);
            let span = spans.entry(row).or_insert((column, next));
            *span = (span.0.min(column), span.1.max(next));
        }
        (drawn.changes, drawn.is_used) = (changes.clone(), true);
        drawn.version = next_version();
        for (row, (first, last)) in spans {
            self.write(queue, drawn, (first, row), (last.saturating_sub(first), 1));
        }
    }

    /// Writes the numbers of some tiles, from one of them.
    fn write(
        &self,
        queue: &wgpu::Queue,
        drawn: &Drawn,
        (left, top): (usize, usize),
        (columns, rows): (usize, usize),
    ) {
        let width = self.map.size().0.max(1);
        let lines = drawn.tiles.chunks(width).enumerate().skip(top).take(rows);
        let numbers = lines.flat_map(|(row, line)| {
            let places = (row.saturating_mul(width)..).zip(line);
            places.skip(left).take(columns).map(|(place, it)| [*it, drawn.dug.slot(place)])
        });
        let bytes: Vec<u8> = numbers.flatten().flat_map(u16::to_le_bytes).collect();
        let size = wgpu::Extent3d {
            width: as_count(columns),
            height: as_count(rows),
            depth_or_array_layers: 1,
        };
        let bytes_per_row = Some(size.width.saturating_mul(4));
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
        let to = wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x: as_count(left), y: as_count(top), z: 0 },
            ..drawn.texture.as_image_copy()
        };
        queue.write_texture(to, &bytes, layout, size);
    }
}

impl Drawn {
    fn bind(&self, map: &TileMap) -> Tiles {
        let rim = map.rim.as_ref().map_or([1.0, 1.0, 1.0, 0.0], |it| {
            let [red, green, blue] = it.color;
            [red, green, blue, it.width * POINTS as f32]
        });
        let dug = self.dug.texture.create_view(&Default::default());
        let view = self.texture.create_view(&Default::default());
        Tiles { view, dug, rim, version: self.version }
    }
}

/// Points along each side of a dug tile with one more around, as in `sprite_place.wgsl`.
const AROUND: u32 = POINTS as u32 + 2;
/// Dug tiles in each row of their texture, as in `sprite_place.wgsl`.
const ACROSS: u32 = 113;
/// Rows of them at most: 2,048 pixels is the largest side that every graphics card takes.
const MOST_ROWS: u32 = 113;

/// How deep the points of the dug tiles of an entity are, one beside another.
struct Dug {
    texture: wgpu::Texture,
    /// By the place of its tile, 1 plus the place of each one in the texture, and what is there.
    slots: BTreeMap<usize, (u16, Vec<u8>)>,
    free: Vec<u16>,
}

impl Dug {
    fn new(device: &wgpu::Device, rows: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dug tiles"),
            size: wgpu::Extent3d {
                width: ACROSS.saturating_mul(AROUND),
                height: rows.saturating_mul(AROUND),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let most = u16::try_from(rows.saturating_mul(ACROSS)).unwrap_or(u16::MAX);
        Self { texture, slots: BTreeMap::new(), free: (1..=most).rev().collect() }
    }

    /// 0 for a tile that is not dug.
    fn slot(&self, place: usize) -> u16 {
        self.slots.get(&place).map_or(0, |it| it.0)
    }

    fn set(&mut self, card: (&wgpu::Device, &wgpu::Queue), place: usize, tile: Option<DugTile>) {
        let Some(tile) = tile else {
            self.free.extend(self.slots.remove(&place).map(|it| it.0));
            return;
        };
        let known = self.slots.get(&place).map(|it| it.0);
        if known.is_none() && self.free.is_empty() {
            self.grow(card);
        }
        // With too many, the last ones are drawn whole.
        let Some(slot) = known.or_else(|| self.free.pop()) else { return };
        let depths: Vec<u8> = tile.depths().collect();
        self.write(card.1, slot, &depths);
        self.slots.insert(place, (slot, depths));
    }

    /// Makes place for twice as many, up to the most that every graphics card takes.
    fn grow(&mut self, (device, queue): (&wgpu::Device, &wgpu::Queue)) {
        let rows = self.texture.height().checked_div(AROUND).unwrap_or(MOST_ROWS);
        if rows >= MOST_ROWS {
            return;
        }
        let mut larger = Self::new(device, rows.saturating_mul(2).min(MOST_ROWS));
        larger.slots = std::mem::take(&mut self.slots);
        larger.free.retain(|it| u32::from(*it) > rows.saturating_mul(ACROSS));
        for (slot, depths) in larger.slots.values() {
            larger.write(queue, *slot, depths);
        }
        *self = larger;
    }

    fn write(&self, queue: &wgpu::Queue, slot: u16, depths: &[u8]) {
        let place = u32::from(slot).saturating_sub(1);
        let size = wgpu::Extent3d { width: AROUND, height: AROUND, depth_or_array_layers: 1 };
        let layout = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(AROUND),
            rows_per_image: None,
        };
        let origin = wgpu::Origin3d {
            x: (place % ACROSS).saturating_mul(AROUND),
            y: (place / ACROSS).saturating_mul(AROUND),
            z: 0,
        };
        let to = wgpu::TexelCopyTextureInfo { origin, ..self.texture.as_image_copy() };
        queue.write_texture(to, depths, layout, size);
    }
}

/// Never the same twice, so that what is kept of a picture is not taken for another one.
fn next_version() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(1);
    LAST.fetch_add(1, Ordering::Relaxed)
}

fn number_of(map: &TileMap, numbers: &BTreeMap<String, u16>, tile: char) -> u16 {
    map.animation(tile).and_then(|it| numbers.get(it)).copied().unwrap_or_default()
}

fn as_count(length: usize) -> u32 {
    u32::try_from(length).unwrap_or(u32::MAX)
}
