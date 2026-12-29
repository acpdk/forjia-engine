//! The tiles of the maps in the graphics card: which drawing each one shows, and those that the
//! rules changed.

use std::cell::RefCell;
use std::collections::BTreeMap;

use forja_schema::{Sheet, TileChanges, TileMap};

/// One map of the scene.
pub(crate) struct LoadedMap {
    pub(crate) sheet: String,
    map: TileMap,
    /// The number of each animation of the sheet, from 1.
    numbers: BTreeMap<String, u16>,
    first: Drawn,
    /// One for each entity with other tiles.
    changed: RefCell<Vec<Drawn>>,
}

/// The tiles of an entity.
struct Drawn {
    changes: TileChanges,
    /// The number of the animation of each tile, row by row; 0 for an empty one.
    tiles: Vec<u16>,
    texture: wgpu::Texture,
    /// Another one after each change.
    version: u64,
    is_used: bool,
}

/// What to bind for the tiles of an entity.
pub(crate) struct Tiles {
    pub(crate) view: wgpu::TextureView,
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
        let numbers: BTreeMap<String, u16> = sheet.animations.keys().cloned().zip(1..).collect();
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
            format: wgpu::TextureFormat::R16Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let changes = TileChanges::default();
        let first = Drawn { changes, tiles, texture, version: 0, is_used: true };
        let loaded = Self {
            sheet: map.sheet.clone(),
            map: map.clone(),
            numbers,
            first,
            changed: RefCell::default(),
        };
        loaded.write(queue, &loaded.first, (0, 0), (columns, rows));
        loaded
    }

    /// The tiles of the entities that show this map, called `name`, in the same order.
    pub(crate) fn follow(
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
                if changes.of(name).is_empty() {
                    return Some(self.first.bind());
                }
                let is_same = |it: &&mut Drawn| it.changes.differences(changes, name).is_empty();
                let same = changed.iter_mut().find(is_same)?;
                same.is_used = true;
                Some(same.bind())
            })
            .collect();
        // Those that changed since the last picture, over the ones that nobody has any more.
        for (tiles, changes) in found.iter_mut().zip(entities).filter(|(it, _)| it.is_none()) {
            let old = changed.iter().position(|it| !it.is_used);
            let old = old.map(|at| changed.swap_remove(at));
            let mut drawn = old.unwrap_or_else(|| self.copy_first(device, queue));
            self.change(queue, name, &mut drawn, changes);
            *tiles = Some(drawn.bind());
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
        let copy = Drawn { changes, tiles, texture, version: 0, is_used: true };
        self.write(queue, &copy, (0, 0), self.map.size());
        copy
    }

    /// Writes only the tiles that are different.
    fn change(&self, queue: &wgpu::Queue, name: &str, drawn: &mut Drawn, changes: &TileChanges) {
        let (columns, _) = self.map.size();
        // The first column to write of each row and the one after the last.
        let mut spans: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for (column, row) in drawn.changes.differences(changes, name) {
            let place = row.saturating_mul(columns).saturating_add(column);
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
        let lines = drawn.tiles.chunks(self.map.size().0.max(1)).skip(top).take(rows);
        let numbers = lines.flat_map(|line| line.iter().skip(left).take(columns));
        let bytes: Vec<u8> = numbers.flat_map(|it| it.to_le_bytes()).collect();
        let size = wgpu::Extent3d {
            width: as_count(columns),
            height: as_count(rows),
            depth_or_array_layers: 1,
        };
        let bytes_per_row = Some(size.width.saturating_mul(2));
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
        let to = wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x: as_count(left), y: as_count(top), z: 0 },
            ..drawn.texture.as_image_copy()
        };
        queue.write_texture(to, &bytes, layout, size);
    }
}

impl Drawn {
    fn bind(&self) -> Tiles {
        Tiles { view: self.texture.create_view(&Default::default()), version: self.version }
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
