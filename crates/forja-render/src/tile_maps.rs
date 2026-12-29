//! The tiles of the maps in the graphics card: which drawing each one shows, with the borders that
//! its neighbours leave free, and those that the rules changed.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use forja_schema::{Animation, Borders, Sheet, TileChanges, TileMap};

/// Set in the number of a tile that joins with its neighbours, as in `sprite.wgsl`. From bit 16 there
/// is one bit for each of [`AROUND`], set when it leaves no border.
const JOINS: u32 = 1 << 24;
/// Set too when its sheet has the inner corners.
const INNER_CORNERS: u32 = 1 << 25;
/// Set too when its sheet is smooth.
const IS_SMOOTH: u32 = 1 << 26;
/// Column and row of the neighbours of a tile, as `sprite.wgsl` reads them.
const AROUND: [(isize, isize); 8] =
    [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)];

/// One map of the scene.
pub(crate) struct LoadedMap {
    pub(crate) sheet: String,
    map: TileMap,
    /// For each animation of the sheet that has borders, what they are and what they join with.
    borders: BTreeMap<u16, Joint>,
    /// The number of each animation of the sheet, from 1.
    numbers: BTreeMap<String, u16>,
    first: Drawn,
    /// One for each entity with other tiles.
    changed: RefCell<Vec<Drawn>>,
}

struct Joint {
    with: BTreeSet<u16>,
    /// [`JOINS`] and what goes with it.
    bits: u32,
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
        let joint = |(name, animation): (&String, &Animation)| {
            let Borders { joins, inner_corners } = animation.borders.as_ref()?;
            let with = joins.iter().chain([name]).filter_map(|it| numbers.get(it).copied());
            let corners = if *inner_corners { INNER_CORNERS } else { 0 };
            let smooth = if sheet.smooth { IS_SMOOTH } else { 0 };
            let joint = Joint { with: with.collect(), bits: JOINS | corners | smooth };
            // Without tiles that show it, nothing has to be looked at.
            let is_shown = map.legend.values().any(|it| it == name);
            is_shown.then_some((*numbers.get(name)?, joint))
        };
        let borders: BTreeMap<u16, Joint> = sheet.animations.iter().filter_map(joint).collect();
        let (columns, rows) = map.size();
        let mut tiles = vec![0_u16; columns.saturating_mul(rows)];
        for (text, tiles) in map.rows.iter().zip(tiles.chunks_mut(columns.max(1))) {
            for (character, tile) in text.chars().zip(tiles) {
                *tile = number_of(map, &numbers, character);
            }
        }
        let format = if borders.is_empty() {
            wgpu::TextureFormat::R16Uint
        } else {
            wgpu::TextureFormat::R32Uint
        };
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
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let changes = TileChanges::default();
        let first = Drawn { changes, tiles, texture, version: 0, is_used: true };
        let loaded = Self {
            sheet: map.sheet.clone(),
            map: map.clone(),
            borders,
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

    /// Writes only the tiles that are different and, when they have borders, those around them.
    fn change(&self, queue: &wgpu::Queue, name: &str, drawn: &mut Drawn, changes: &TileChanges) {
        let (columns, rows) = self.map.size();
        let around = usize::from(!self.borders.is_empty());
        // The first column to write of each row and the one after the last.
        let mut spans: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for (column, row) in drawn.changes.differences(changes, name) {
            let place = row.saturating_mul(columns).saturating_add(column);
            let tile = changes.tile(name, &self.map, column, row);
            let Some((old, tile)) = drawn.tiles.get_mut(place).zip(tile) else { continue };
            *old = number_of(&self.map, &self.numbers, tile);
            let first = column.saturating_sub(around);
            let last = column.saturating_add(around).saturating_add(1).min(columns);
            let last_row = row.saturating_add(around).min(rows.saturating_sub(1));
            for row in row.saturating_sub(around)..=last_row {
                let span = spans.entry(row).or_insert((first, last));
                *span = (span.0.min(first), span.1.max(last));
            }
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
        let places = (top..top.saturating_add(rows))
            .flat_map(|row| (left..left.saturating_add(columns)).map(move |column| (column, row)));
        let numbers = places.map(|(column, row)| self.number(&drawn.tiles, column, row));
        let has_borders = !self.borders.is_empty();
        let bytes: Vec<u8> = if has_borders {
            numbers.flat_map(u32::to_le_bytes).collect()
        } else {
            numbers.flat_map(|it| (it as u16).to_le_bytes()).collect()
        };
        let size = wgpu::Extent3d {
            width: as_count(columns),
            height: as_count(rows),
            depth_or_array_layers: 1,
        };
        let bytes_per_row = Some(size.width.saturating_mul(if has_borders { 4 } else { 2 }));
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
        let to = wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d { x: as_count(left), y: as_count(top), z: 0 },
            ..drawn.texture.as_image_copy()
        };
        queue.write_texture(to, &bytes, layout, size);
    }

    /// What the shader reads of a tile.
    fn number(&self, tiles: &[u16], column: usize, row: usize) -> u32 {
        let (columns, rows) = self.map.size();
        let place = |column: usize, row: usize| row.saturating_mul(columns).saturating_add(column);
        let own = tiles.get(place(column, row)).copied().unwrap_or_default();
        let Some(joint) = self.borders.get(&own) else { return own.into() };
        let joins = |(right, down): (isize, isize)| {
            let column = column.checked_add_signed(right).filter(|it| *it < columns);
            let row = row.checked_add_signed(down).filter(|it| *it < rows);
            // The ground goes on outside the map.
            let Some((column, row)) = column.zip(row) else { return true };
            tiles.get(place(column, row)).is_some_and(|it| joint.with.contains(it))
        };
        let free = (16..).zip(AROUND).filter(|(_, it)| joins(*it));
        let bits = free.fold(0, |bits, (bit, _)| bits | (1_u32 << bit));
        u32::from(own) | bits | joint.bits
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
