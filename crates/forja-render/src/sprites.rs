use std::collections::BTreeMap;

use forja_assets::Texture;
use forja_schema::{Sheet, TileMap};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use crate::flat_shadows::number_of_map;
use crate::frame::to_bytes;
use crate::grid::Grid;
use crate::past::{Moves, Past, Steps};
use crate::sight::{Ball, Places, mark_of};
use crate::view::{LatePipeline, Stage, Views};
use crate::{Art, Frame, Item, PlacedMap, PlacedSprite, SheetArt};

const VERTICES: u32 = 4;
const BYTES_PER_PLACE: u64 = 72;
/// The cell of a map, whose tiles say their own.
const EACH_TILE: f32 = -1.0;
/// How a sheet receives light, as in `sprite.wgsl`; 0 when it does not.
const BY_RELIEF: u32 = 1;
const EVENLY: u32 = 2;
/// Places of `cells` in the shader, one for each animation of a sheet.
const CELLS: usize = forja_schema::MAX_ANIMATIONS;

/// Draws the sprites and tile maps that were loaded before.
pub(crate) struct Sprites {
    picture: LatePipeline,
    around: LatePipeline,
    room: LatePipeline,
    depth: LatePipeline,
    shadows: LatePipeline,
    moved: LatePipeline,
    layouts: Layouts,
    sheets: BTreeMap<String, LoadedSheet>,
    maps: BTreeMap<String, LoadedMap>,
    /// What a sprite binds where a map has its tiles.
    one_tile: wgpu::BindGroup,
}

/// What a sheet and the tiles of a map bind.
struct Layouts {
    sheet: wgpu::BindGroupLayout,
    tiles: wgpu::BindGroupLayout,
}

struct LoadedSheet {
    sheet: Sheet,
    bindings: wgpu::BindGroup,
}

struct LoadedMap {
    sheet: String,
    tiles: wgpu::TextureView,
}

/// The sprites and maps of one picture, ready to draw.
pub(crate) struct Prepared<'a> {
    places: wgpu::Buffer,
    batches: Vec<Batch<'a>>,
    /// What `places` has.
    pub(crate) things: Places,
    pub(crate) moves: Option<Moves>,
}

/// Images of the same sheet, drawn together.
struct Batch<'a> {
    sheet: &'a wgpu::BindGroup,
    /// Nothing for sprites.
    tiles: Option<wgpu::BindGroup>,
    places: std::ops::Range<u32>,
}

impl Sprites {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, views: &Views) -> Self {
        let layouts = Layouts::new(device);
        let shader = Stage::compile(
            device,
            "sprites",
            concat!(include_str!("moved.wgsl"), include_str!("sprite.wgsl")),
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprites"),
            bind_group_layouts: &[Some(&views.layout), Some(&layouts.sheet), Some(&layouts.tiles)],
            immediate_size: 0,
        });
        let late = |stage| {
            let (device, layout, shader) = (device.clone(), layout.clone(), shader.clone());
            LatePipeline::new(Box::new(move || create_pipeline(&device, &layout, &shader, stage)))
        };
        let tile = upload(device, queue, wgpu::TextureFormat::R16Uint, (1, 1), &[0; 2]);
        let one_tile = bind_tiles(device, &layouts, &tile, &[]);
        Self {
            picture: late(Stage::Picture),
            around: late(Stage::Around),
            room: late(Stage::Room),
            depth: late(Stage::Depth),
            shadows: late(Stage::Shadows),
            moved: late(Stage::Moved),
            layouts,
            sheets: BTreeMap::new(),
            maps: BTreeMap::new(),
            one_tile,
        }
    }

    pub(crate) fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, art: &Art) {
        if !art.sheets.is_empty() {
            // Now and not with the first one, which may come in the middle of a game.
            for pipeline in [&self.picture, &self.depth, &self.shadows, &self.moved] {
                LatePipeline::force(pipeline);
            }
        }
        let sheets = art.sheets.iter().map(|(name, sheet)| {
            let bindings = self.bind_sheet(device, queue, sheet);
            (name.clone(), LoadedSheet { sheet: sheet.sheet.clone(), bindings })
        });
        self.sheets = sheets.collect();
        let maps = art.maps.iter().filter_map(|(name, map)| {
            let sheet = &self.sheets.get(&map.sheet)?.sheet;
            let (size, bytes) = tile_bytes(map, sheet);
            let tiles = upload(device, queue, wgpu::TextureFormat::R16Uint, size, &bytes);
            Some((name.clone(), LoadedMap { sheet: map.sheet.clone(), tiles }))
        });
        self.maps = maps.collect();
    }

    fn bind_sheet(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        SheetArt { sheet, image, relief }: &SheetArt,
    ) -> wgpu::BindGroup {
        let [width, height] = sheet.cell;
        let columns = image.width.checked_div(width).unwrap_or_default().max(1);
        let light = if relief.is_some() { BY_RELIEF } else { u32::from(sheet.lit) * EVENLY };
        let numbers = [width, height, columns, light];
        let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sheet"),
            contents: &numbers.map(u32::to_le_bytes).concat(),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let load = |format, texture: &Texture| {
            upload(device, queue, format, (texture.width, texture.height), &texture.rgba)
        };
        let data = wgpu::TextureFormat::Rgba8Unorm;
        let color = load(wgpu::TextureFormat::Rgba8UnormSrgb, image);
        let relief = match relief {
            Some(relief) => load(data, relief),
            None => upload(device, queue, data, (1, 1), &[0; 4]),
        };
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sheet"),
            layout: &self.layouts.sheet,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: numbers.as_entire_binding() },
                texture_entry(1, &color),
                texture_entry(2, &relief),
            ],
        })
    }

    /// What names a sheet, an animation or a map that is not there, to draw it as a shape and make
    /// the mistake visible.
    pub(crate) fn missing<'a>(&'a self, frame: &'a Frame) -> impl Iterator<Item = Item> + 'a {
        let sprites = frame.sprites.iter().filter(|it| self.cell_of(it, frame.tick).is_none());
        let maps = frame.maps.iter().filter(|it| !self.maps.contains_key(&it.map));
        sprites.map(|it| it.item).chain(maps.map(|it| it.item))
    }

    fn cell_of(&self, placed: &PlacedSprite, tick: u64) -> Option<u32> {
        let sprite = &placed.sprite;
        let animation = self.sheets.get(&sprite.sheet)?.sheet.animations.get(&sprite.animation)?;
        animation.cell_after(tick.saturating_sub(sprite.start))
    }

    /// With a grid, each image starts at a whole pixel.
    pub(crate) fn prepare(
        &self,
        device: &wgpu::Device,
        frame: &Frame,
        grid: Option<&Grid>,
        past: Option<&Past>,
    ) -> Prepared<'_> {
        let mut by_sheet: BTreeMap<&str, Vec<(Place, &Item)>> = BTreeMap::new();
        for (number, placed) in (1_u32..).zip(&frame.sprites) {
            let Some(cell) = self.cell_of(placed, frame.tick) else { continue };
            // Its own edges leave all of it in the light.
            let blocks = if placed.blocks_light { [number as f32, f32::MAX] } else { [0.0; 2] };
            let place = Place::new(&placed.item, grid, cell as f32, placed.sprite.flipped, blocks);
            by_sheet.entry(&placed.sprite.sheet).or_default().push((place, &placed.item));
        }
        let (mut things, mut steps) = (Places::default(), Steps::default());
        let mut batches = Vec::new();
        let mut add = |sheet, tiles, added: Vec<(Place, &Item)>, mark| {
            let first = things.count();
            for (place, item) in added {
                things.push(&to_bytes(&place.0), Ball::around(item), mark);
                steps.push(past, item, false);
            }
            batches.push(Batch { sheet, tiles, places: first..things.count() });
        };
        for (name, added) in by_sheet {
            let Some(sheet) = self.sheets.get(name) else { continue };
            add(&sheet.bindings, None, added, mark_of(name));
        }
        for (index, PlacedMap { map: name, item, blocks_light, .. }) in
            frame.maps.iter().enumerate()
        {
            let Some(map) = self.maps.get(name) else { continue };
            let Some(sheet) = self.sheets.get(&map.sheet) else { continue };
            let animations = sheet.sheet.animations.values();
            let cells: Vec<u32> =
                animations.map(|it| it.cell_after(frame.tick).unwrap_or_default()).collect();
            let tiles = bind_tiles(device, &self.layouts, &map.tiles, &cells);
            // The light goes a tile into the ground.
            let [width, height, _] = item.size;
            let (columns, rows) = (map.tiles.texture().width(), map.tiles.texture().height());
            let deep = (width / columns as f32).min(height / rows as f32);
            let number = number_of_map(frame, index) as f32;
            let blocks = if *blocks_light { [number, deep] } else { [0.0; 2] };
            let place = (Place::new(item, grid, EACH_TILE, false, blocks), item);
            add(&sheet.bindings, Some(tiles), vec![place], mark_of((name, cells)));
        }
        let places = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("places of the sprites"),
            contents: &things.bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        Prepared { places, batches, things, moves: steps.finish(device) }
    }

    /// The first group of bindings is already there.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
    ) {
        let moves = prepared.moves.as_ref().filter(|_| stage == Stage::Moved);
        if prepared.batches.is_empty() || (stage == Stage::Moved && moves.is_none()) {
            return;
        }
        pass.set_pipeline(match stage {
            Stage::Picture => &self.picture,
            Stage::Around => &self.around,
            Stage::Room => &self.room,
            Stage::Depth => &self.depth,
            Stage::Shadows => &self.shadows,
            Stage::Moved => &self.moved,
            Stage::Shiny => return,
        });
        pass.set_vertex_buffer(0, prepared.places.slice(..));
        if let Some(moves) = moves {
            pass.set_vertex_buffer(1, moves.buffer.slice(..));
        }
        for batch in &prepared.batches {
            pass.set_bind_group(1, batch.sheet, &[]);
            pass.set_bind_group(2, batch.tiles.as_ref().unwrap_or(&self.one_tile), &[]);
            let places = vec![batch.places.clone()];
            for places in moves.map_or(places.clone(), |moves| moves.among(places)) {
                pass.draw(0..VERTICES, places);
            }
        }
    }
}

/// Where an image goes, as the shader's vertex attributes expect it.
struct Place([f32; 18]);

impl Place {
    /// `blocks` has the number that it has in the flat shadows, and how many metres the light goes
    /// into it.
    fn new(
        item: &Item,
        grid: Option<&Grid>,
        cell: f32,
        is_flipped: bool,
        [number, deep]: [f32; 2],
    ) -> Self {
        let turn = Quat::from_array(item.rotation);
        let [width, height, _] = item.size;
        let [x, y, z] = item.position;
        let [right_x, right_y, right_z] = (turn * Vec3::X * width).to_array();
        let [up_x, up_y, up_z] = (turn * Vec3::Y * height).to_array();
        let [red, green, blue] = item.color;
        let offset = grid.map_or(Vec3::ZERO, |grid| grid.offset_of(item));
        let flip = f32::from(u8::from(is_flipped));
        Self([
            x, y, z, right_x, right_y, right_z, up_x, up_y, up_z, red, green, blue, cell, offset.x,
            offset.y, flip, number, deep,
        ])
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

fn texture_entry(binding: u32, view: &wgpu::TextureView) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }
}

fn bind_tiles(
    device: &wgpu::Device,
    layouts: &Layouts,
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
        layout: &layouts.tiles,
        entries: &[
            texture_entry(0, tiles),
            wgpu::BindGroupEntry { binding: 1, resource: cells.as_entire_binding() },
        ],
    })
}

/// Puts an image in the graphics card without smaller copies, which would mix its pixels.
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    (width, height): (u32, u32),
    bytes: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sheet"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let bytes_per_row = as_count(bytes.len()).checked_div(height);
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row, rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), bytes, layout, size);
    texture.create_view(&Default::default())
}

impl Layouts {
    fn new(device: &wgpu::Device) -> Self {
        let numbers = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let image = |sample_type| wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let layout = |label, types: &[wgpu::BindingType]| {
            let entries = (0..).zip(types).map(|(binding, ty)| wgpu::BindGroupLayoutEntry {
                binding,
                // The function for each corner asks how many tiles there are.
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: *ty,
                count: None,
            });
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries.collect::<Vec<_>>(),
            })
        };
        let colors = image(wgpu::TextureSampleType::Float { filterable: false });
        Self {
            sheet: layout("sheet", &[numbers, colors, colors]),
            tiles: layout("tiles", &[image(wgpu::TextureSampleType::Uint), numbers]),
        }
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
) -> wgpu::RenderPipeline {
    let targets = stage.targets(None);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sprites"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(stage.vertex_entry_point()),
            compilation_options: stage.options(),
            buffers: &[
            Some(wgpu::VertexBufferLayout {
                array_stride: BYTES_PER_PLACE,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3, 4 => Float32,
                    5 => Float32x2, 6 => Float32, 7 => Float32x2
                ],
            }),
            (stage == Stage::Moved).then_some(Moves::LAYOUT),
            ],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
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
