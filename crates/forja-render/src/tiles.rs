//! What the programs of `.made` surfaces said, kept in tiles so that it is not asked again in every pixel
//! of every picture.
//!
//! Space inside a model is cut in cubes, by level: each level has texels twice as wide as the one before.
//! The surface inside a cube is drawn from the axis that it faces, and the program runs once for each
//! texel. A pixel finds its tile from its place in the model, so nothing changes with the triangles that
//! are drawn, and things that repeat share their tiles.
// The numbers that go around come from the lists themselves.
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use glam::{IVec3, Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::frame::to_bytes;
use crate::sight::{Ball, Sight};

/// Texels of the side of a tile that belong to its cube. `made.wgsl` has the same numbers.
const INNER: u32 = 64;
/// The same with one more at each side, for the pixels between two tiles.
const SIDE: u32 = INNER + 2;
const COLUMNS: u32 = 62;
const ROWS: u32 = 48;
const SLOTS: u32 = COLUMNS * ROWS;
/// Cubes one behind the other that share a tile, so that a surface that leans needs fewer.
const DEEP: i32 = 4;
/// How far out of its cubes, as a share of its side, a tile still has the surface.
const MARGIN: f32 = 0.125;
/// Entries of the table. Little more than a third are used, so most are found at the first try.
const TABLE: u32 = 8192;
/// The finest texels measure 2^-14 metres.
const FINEST: i32 = -14;
/// Tiles of a side of what one pass draws.
const BATCH_SIDE: u32 = 8;
const BATCH: usize = (BATCH_SIDE * BATCH_SIDE) as usize;
/// Pixels of a picture for each new tile that it may draw, when others follow. It makes that work a third
/// of what the program would be in every pixel.
const PIXELS_OF_TILE: u32 = 14_000;
/// Most triangles that are cut in smaller cubes in a picture that others follow.
const MOST_CUT: usize = 16_000;
/// Cubes with more triangles than this are cut while the game loads.
const LARGE: usize = 4_000;
/// Pictures in which a new tile takes the place of the coarser one.
const FADE: u32 = 8;
/// A pixel goes to the next level when its texels are this many times narrower than it.
const EARLY: f32 = 1.189_207_1;
/// The share of the surface of a cube that may be left to the program.
const UNSEEN: f32 = 0.06;
/// A surface whose middle looks away more than this, as a cosine, is hardly seen.
const TURNED_AWAY: f32 = 0.2;
/// How much better than its middle, as a cosine, some of a surface is seen.
const LEANS_MORE: f32 = 0.1;
/// A surface that leans more than this from an axis, as a cosine, needs another one.
const SEEN_WELL: f32 = 0.35;
/// How much wider texels are, by quarters of a level.
const QUARTERS: [f32; 4] = [1.0, 1.189_207_1, core::f32::consts::SQRT_2, 1.681_792_8];
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const LOOK: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// A cube, seen from one of the six axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    made: u32,
    level: i32,
    /// The first of its cubes, where the one along the axis is counted by [`DEEP`].
    cube: [i32; 3],
    axis: u8,
}

/// The textures with every tile, and the table that says where each one is.
pub(crate) struct Tiles {
    color: wgpu::Texture,
    look: wgpu::Texture,
    pub(crate) color_view: wgpu::TextureView,
    pub(crate) look_view: wgpu::TextureView,
    pub(crate) table: wgpu::Buffer,
    pub(crate) sampler: wgpu::Sampler,
    /// Where new ones are drawn before they are copied to their place.
    fresh: [wgpu::Texture; 3],
    layout: wgpu::PipelineLayout,
    group_layout: wgpu::BindGroupLayout,
    kept: RefCell<Kept>,
    next: Cell<u32>,
}

#[derive(Default)]
struct Kept {
    slots: BTreeMap<Key, Slot>,
    picture: u32,
    /// Quarters of a level that everything is coarser, because there is no room for more.
    coarser: u16,
    /// The table that the graphics card has.
    table: Vec<u8>,
}

#[derive(Clone, Copy)]
struct Slot {
    place: u32,
    born: u32,
    used: u32,
}

/// What draws the tiles of one surface, and where that surface is.
pub(crate) struct Surface {
    pub(crate) made: u32,
    pipeline: wgpu::RenderPipeline,
    /// The three corners of each triangle.
    triangles: Vec<[Vec3; 3]>,
    /// Where each one faces, as long as it is large.
    facing: Vec<Vec3>,
    corners: Vec<[u32; 3]>,
    coarsest: i32,
    cubes: RefCell<Cubes>,
    roots: Vec<[i32; 3]>,
}

/// By level and place.
type Cubes = BTreeMap<(i32, [i32; 3]), Cube>;

/// What is known of a cube.
struct Cube {
    /// Whether those of the next level that are inside are known too.
    is_cut: bool,
    /// Triangles in it or near its sides.
    triangles: Vec<u32>,
    /// The axes that they face, with the middle of where they do and how far from it, as a cosine.
    axes: Vec<(u8, Vec3, f32)>,
}

/// A surface in the picture.
pub(crate) struct Seen<'a> {
    pub(crate) surface: &'a Surface,
    pub(crate) material: &'a wgpu::BindGroup,
    pub(crate) vertices: &'a wgpu::Buffer,
    /// Moves a point of the model to each of its places.
    pub(crate) places: Vec<Mat4>,
}

/// From where the picture is seen.
pub(crate) struct Eye<'a> {
    pub(crate) sight: &'a Sight,
    /// As [`crate::frame::eye_of`].
    pub(crate) eye: [f32; 4],
    /// How much finer than its pixels the picture needs things.
    pub(crate) finer: f32,
    /// Whether no other picture follows, so that everything has to be there at once.
    pub(crate) is_alone: bool,
    /// How many the picture has.
    pub(crate) pixels: u32,
}

impl Tiles {
    pub(crate) fn new(device: &wgpu::Device, materials: &wgpu::BindGroupLayout) -> Self {
        let texture = |format, (width, height), usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("tiles"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        let whole = (COLUMNS * SIDE, ROWS * SIDE);
        let used = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let batch = (BATCH_SIDE * SIDE, BATCH_SIDE * SIDE);
        let [color, look] = [COLOR, LOOK].map(|format| texture(format, whole, used));
        let group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tile"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        Self {
            color_view: color.create_view(&Default::default()),
            look_view: look.create_view(&Default::default()),
            color,
            look,
            table: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("tiles"),
                size: 16 + 16 * u64::from(TABLE),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            fresh: [COLOR, LOOK, DEPTH].map(|format| texture(format, batch, drawn)),
            layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("tiles"),
                bind_group_layouts: &[Some(&group_layout), Some(materials)],
                immediate_size: 0,
            }),
            group_layout,
            kept: RefCell::default(),
            next: Cell::new(1),
        }
    }

    /// A number for a surface that no other has had.
    pub(crate) fn name(&self) -> u32 {
        let name = self.next.get();
        // The table keeps 8 bits: with more surfaces than that in a game, two would share their tiles.
        self.next.set(name % 255 + 1);
        name
    }

    /// Forgets every tile.
    pub(crate) fn forget(&self) {
        *self.kept.borrow_mut() = Kept::default();
    }

    /// Draws the tiles that `eye` needs and are not there, and says where each one is.
    pub(crate) fn update(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        seen: &[Seen<'_>],
        eye: &Eye<'_>,
    ) {
        let kept = &mut *self.kept.borrow_mut();
        kept.picture += 1;
        if eye.is_alone {
            // What a picture that is alone shows does not depend on those before.
            kept.coarser = 0;
        }
        let mut needed;
        loop {
            needed = BTreeMap::new();
            let mut left = if eye.is_alone { usize::MAX } else { MOST_CUT };
            for (index, it) in seen.iter().enumerate() {
                for matrix in &it.places {
                    it.surface.ask(eye, matrix, kept.coarser, index, &mut needed, &mut left);
                }
            }
            if needed.len() <= SLOTS as usize || kept.coarser >= 40 {
                break;
            }
            kept.coarser += 1;
        }
        // Not at once, so that it does not go back and forth.
        if needed.len() < SLOTS as usize * 3 / 5 && kept.coarser > 0 {
            kept.coarser -= 1;
        }
        // First those that are coarser than what is needed, because they cover more of the picture.
        let mut missing: Vec<_> =
            needed.iter().filter(|(key, _)| !kept.slots.contains_key(key)).collect();
        missing.sort_by_key(|(key, (late, _))| (std::cmp::Reverse(*late), key.made, **key));
        if !eye.is_alone {
            missing.truncate((eye.pixels / PIXELS_OF_TILE).max(8) as usize);
        }
        for key in needed.keys() {
            if let Some(slot) = kept.slots.get_mut(key) {
                slot.used = kept.picture;
            }
        }
        let mut free = kept.free(missing.len()).into_iter();
        let born = if eye.is_alone { kept.picture.wrapping_sub(FADE) } else { kept.picture };
        let mut placed = Vec::new();
        for (key, (_, index)) in missing {
            let Some(place) = free.next() else { break };
            kept.slots.insert(*key, Slot { place, born, used: kept.picture });
            placed.push((*key, place, &seen[*index]));
        }
        for batch in placed.chunks(BATCH) {
            self.draw(device, encoder, batch);
        }
        let table = kept.table(eye.is_alone);
        if table != kept.table {
            queue.write_buffer(&self.table, 0, &table);
            kept.table = table;
        }
    }

    /// Draws some tiles and copies each one to its place.
    fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        batch: &[(Key, u32, &Seen<'_>)],
    ) {
        let (mut numbers, mut indices, mut ranges) = (Vec::new(), Vec::<u8>::new(), Vec::new());
        for (key, _, seen) in batch {
            let texel = texel_of(key.level);
            let side = texel * INNER as f32;
            let corner = IVec3::from(key.cube_at(0)).as_vec3() * side;
            let axis = f32::from(key.axis);
            numbers.extend(to_bytes(&[corner.to_array(), [side, axis, texel]].concat()));
            // From one set of numbers to the next there are 256 bytes, as the default limits ask.
            numbers.resize(numbers.len().next_multiple_of(256), 0);
            let start = indices.len() / 4;
            let toward = direction_of(key.axis);
            for index in seen.surface.triangles_of(key) {
                let index = index as usize;
                if seen.surface.facing[index].dot(toward) > 0.0 {
                    indices.extend_from_slice(
                        seen.surface.corners[index].map(u32::to_le_bytes).as_flattened(),
                    );
                }
            }
            ranges.push(start as u32..(indices.len() / 4) as u32);
        }
        if indices.is_empty() {
            return;
        }
        let buffer = |contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("tiles"),
                contents,
                usage,
            })
        };
        let numbers = buffer(&numbers, wgpu::BufferUsages::UNIFORM);
        let indices = buffer(&indices, wgpu::BufferUsages::INDEX);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tiles"),
            layout: &self.group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &numbers,
                    offset: 0,
                    size: wgpu::BufferSize::new(32),
                }),
            }],
        });
        let views = self.fresh.each_ref().map(|it| it.create_view(&Default::default()));
        let target = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tiles"),
            color_attachments: &[target(&views[0]), target(&views[1])],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &views[2],
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        for (index, ((_, _, seen), range)) in (0_u32..).zip(batch.iter().zip(ranges)) {
            let (x, y) = corner_of(index, BATCH_SIDE);
            pass.set_viewport(x as f32, y as f32, SIDE as f32, SIDE as f32, 0.0, 1.0);
            pass.set_scissor_rect(x, y, SIDE, SIDE);
            pass.set_pipeline(&seen.surface.pipeline);
            pass.set_bind_group(0, &group, &[index * 256]);
            pass.set_bind_group(1, seen.material, &[]);
            pass.set_vertex_buffer(0, seen.vertices.slice(..));
            pass.draw_indexed(range, 0, 0..1);
        }
        drop(pass);
        for (index, (_, place, _)) in (0_u32..).zip(batch) {
            let (from, to) = (corner_of(index, BATCH_SIDE), corner_of(*place, COLUMNS));
            for (source, target) in self.fresh.iter().zip([&self.color, &self.look]) {
                let at = |texture, (x, y)| wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                };
                let size = wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: 1 };
                encoder.copy_texture_to_texture(at(source, from), at(target, to), size);
            }
        }
    }
}

impl Key {
    /// Of all that have a cube, the one that sees it from `axis`.
    fn of(made: u32, level: i32, mut cube: [i32; 3], axis: u8) -> Self {
        let along = &mut cube[usize::from(axis / 2)];
        *along = along.div_euclid(DEEP);
        Self { made, level, cube, axis }
    }

    /// One of its cubes.
    fn cube_at(&self, step: i32) -> [i32; 3] {
        let mut cube = self.cube;
        let along = &mut cube[usize::from(self.axis / 2)];
        *along = *along * DEEP + step;
        cube
    }
}

impl Kept {
    /// The places of up to `count` tiles, those that nobody used for longest after the empty ones.
    fn free(&mut self, count: usize) -> Vec<u32> {
        let mut taken = vec![false; SLOTS as usize];
        self.slots.values().for_each(|it| taken[it.place as usize] = true);
        let mut free: Vec<_> = (0..SLOTS).filter(|it| !taken[*it as usize]).take(count).collect();
        if free.len() < count {
            let mut old: Vec<_> = self
                .slots
                .iter()
                .filter(|(_, it)| it.used != self.picture)
                .map(|(key, it)| (it.used, *key))
                .collect();
            old.sort_unstable();
            for (_, key) in old.into_iter().take(count - free.len()) {
                free.extend(self.slots.remove(&key).map(|it| it.place));
            }
        }
        free
    }

    /// The table of `made.wgsl`: how much coarser everything is, and then an entry for each tile.
    fn table(&self, only_used: bool) -> Vec<u8> {
        let empty = [0, 0, u32::MAX, 0];
        let mut table = vec![empty; TABLE as usize];
        for (key, slot) in &self.slots {
            if only_used && slot.used != self.picture {
                continue;
            }
            let [a, b] = packed(key);
            let mut at = hash(a, b);
            while table[at as usize][2] != u32::MAX {
                at = (at + 1) % TABLE;
            }
            let age = self.picture.wrapping_sub(slot.born).saturating_add(1).min(FADE);
            table[at as usize] = [a, b, slot.place, (age as f32 / FADE as f32).to_bits()];
        }
        let first = [(f32::from(self.coarser) / 4.0).to_bits(), 0, 0, 0];
        [first].into_iter().chain(table).flatten().flat_map(u32::to_le_bytes).collect()
    }
}

/// As `made.wgsl` looks for it.
fn packed(key: &Key) -> [u32; 2] {
    let [x, y, z] = key.cube.map(|it| (it + 0x8000) as u32 & 0xffff);
    let level = (key.level - FINEST) as u32 & 31;
    [x | y << 16, z | u32::from(key.axis) << 16 | level << 19 | key.made << 24]
}

fn hash(a: u32, b: u32) -> u32 {
    let mut bits = a.wrapping_mul(0x8da6_b343) ^ b.wrapping_mul(0xd816_3841);
    bits = (bits ^ bits >> 15).wrapping_mul(0x2c1b_3c6d);
    (bits ^ bits >> 13) % TABLE
}

/// The place of a tile among others in rows of `columns`.
fn corner_of(index: u32, columns: u32) -> (u32, u32) {
    (index % columns * SIDE, index / columns * SIDE)
}

fn texel_of(level: i32) -> f32 {
    f32::from_bits(((level + 127) as u32) << 23)
}

/// The level whose texels are the widest not above `width`.
fn level_of(width: f32) -> i32 {
    ((width.max(1e-6).to_bits() >> 23) as i32 - 127).min(20)
}

fn direction_of(axis: u8) -> Vec3 {
    let along = Vec3::AXES[usize::from(axis / 2)];
    if axis.is_multiple_of(2) { along } else { -along }
}

impl Surface {
    /// `cell` is how wide the triangles are, more or less. Beyond it nobody asks the program.
    pub(crate) fn new(
        (device, tiles): (&wgpu::Device, &Tiles),
        shader: &wgpu::ShaderModule,
        mesh: &forja_assets::Mesh,
        (made, cell): (u32, f32),
    ) -> Self {
        let corners: Vec<[u32; 3]> = mesh.indices.as_chunks::<3>().0.to_vec();
        let of = |it: &[u32; 3]| it.map(|it| &mesh.vertices[it as usize]);
        let triangles: Vec<_> = corners.iter().map(|it| of(it).map(|it| it.position)).collect();
        let facing = triangles.iter().map(|[a, b, c]| (b - a).cross(c - a));
        let mut surface = Self {
            made,
            pipeline: create_pipeline(device, &tiles.layout, shader),
            facing: facing.collect(),
            coarsest: level_of(cell * EARLY).max(FINEST) + 1,
            triangles,
            corners,
            cubes: RefCell::default(),
            roots: Vec::new(),
        };
        let all: Vec<u32> = (0..surface.corners.len() as u32).collect();
        let cubes = surface.cut(&all, surface.coarsest, None);
        surface.roots = cubes.keys().map(|(_, cube)| *cube).collect();
        let mut large: Vec<_> = cubes.keys().copied().collect();
        let mut cubes = cubes;
        while let Some(at) = large.pop() {
            if at.0 > FINEST && cubes.get(&at).is_some_and(|it| it.triangles.len() > LARGE) {
                surface.go_into(&mut cubes, at);
                large.extend(below(at));
            }
        }
        surface.cubes = RefCell::new(cubes);
        surface
    }

    /// The cubes of a level that have some of `triangles`, only those of `parent` if there is one.
    fn cut(&self, triangles: &[u32], level: i32, parent: Option<[i32; 3]>) -> Cubes {
        let side = texel_of(level) * INNER as f32;
        let mut lists: BTreeMap<[i32; 3], (Vec<u32>, bool)> = BTreeMap::new();
        for index in triangles {
            let [a, b, c] = self.triangles[*index as usize];
            let (low, high) = (a.min(b).min(c), a.max(b).max(c));
            let cube = |at: Vec3, more: f32| (at / side + more).floor().as_ivec3();
            let (first, last) = (cube(low, -MARGIN), cube(high, MARGIN));
            let (inner_first, inner_last) = (cube(low, 0.0), cube(high, 0.0));
            for z in first.z..=last.z {
                for y in first.y..=last.y {
                    for x in first.x..=last.x {
                        let it = IVec3::new(x, y, z);
                        if parent.is_some_and(|parent| it >> 1 != IVec3::from(parent)) {
                            continue;
                        }
                        let list = lists.entry(it.to_array()).or_default();
                        list.0.push(*index);
                        list.1 |= it.cmpge(inner_first).all() && it.cmple(inner_last).all();
                    }
                }
            }
        }
        let has_surface = lists.into_iter().filter(|(_, (_, is_inside))| *is_inside);
        has_surface
            .map(|(cube, (triangles, _))| {
                let axes = self.axes_of(&triangles);
                ((level, cube), Cube { is_cut: false, triangles, axes })
            })
            .collect()
    }

    /// Makes the cubes of the next level inside one, if they are not there.
    fn go_into(&self, cubes: &mut Cubes, (level, cube): (i32, [i32; 3])) {
        let Some(it) = cubes.get_mut(&(level, cube)).filter(|it| !it.is_cut) else { return };
        it.is_cut = true;
        let more = self.cut(&it.triangles, level - 1, Some(cube));
        cubes.extend(more);
    }

    /// The triangles that a tile shows.
    fn triangles_of(&self, key: &Key) -> Vec<u32> {
        let cubes = &mut *self.cubes.borrow_mut();
        let mut found = Vec::new();
        for step in 0..DEEP {
            let cube = key.cube_at(step);
            let is_known = cubes.contains_key(&(key.level, cube));
            let from = if is_known { self.coarsest } else { key.level };
            for level in (from + 1..=self.coarsest).rev() {
                let up = IVec3::from(cube) >> (level - key.level);
                self.go_into(cubes, (level, up.to_array()));
            }
            found.extend(cubes.get(&(key.level, cube)).iter().flat_map(|it| &it.triangles));
        }
        // One may be in several cubes.
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The fewest axes from which nearly all of some triangles are seen well.
    fn axes_of(&self, triangles: &[u32]) -> Vec<(u8, Vec3, f32)> {
        let mut left: Vec<Vec3> = triangles.iter().map(|it| self.facing[*it as usize]).collect();
        let enough: f32 = left.iter().map(|it| it.length()).sum::<f32>() * UNSEEN;
        let mut axes = Vec::new();
        for _ in 0..6 {
            if left.iter().map(|it| it.length()).sum::<f32>() <= enough {
                break;
            }
            let seen = |axis: u8| {
                let toward = direction_of(axis);
                left.iter().map(|it| it.dot(toward).max(0.0)).sum::<f32>()
            };
            let best = (0..6).max_by(|a, b| seen(*a).total_cmp(&seen(*b))).unwrap_or(0);
            let toward = direction_of(best);
            let (taken, rest): (Vec<Vec3>, Vec<Vec3>) =
                left.iter().partition(|it| it.dot(toward) > it.length() * SEEN_WELL);
            left = rest;
            let Some(middle) = taken.iter().sum::<Vec3>().try_normalize() else { break };
            let least =
                taken.iter().map(|it| it.normalize_or_zero().dot(middle)).fold(1.0, f32::min);
            axes.push((best, middle, least));
        }
        axes
    }

    /// Adds to `needed` the tiles that `eye` needs of the surface at `matrix`, each with how many levels
    /// coarser it is than what is seen there.
    fn ask(
        &self,
        eye: &Eye<'_>,
        matrix: &Mat4,
        coarser: u16,
        index: usize,
        needed: &mut BTreeMap<Key, (i32, usize)>,
        left: &mut usize,
    ) {
        let coarser = QUARTERS[usize::from(coarser % 4)] * texel_of(i32::from(coarser / 4));
        let scale = matrix.x_axis.truncate().length();
        let back = matrix.inverse();
        let [x, y, z, is_near] = eye.eye;
        let eye_at = Vec3::new(x, y, z);
        let eye_at = if is_near > 0.0 {
            back.transform_point3(eye_at)
        } else {
            back.transform_vector3(eye_at).normalize_or_zero()
        };
        let cubes = &mut *self.cubes.borrow_mut();
        let mut open: Vec<_> = self.roots.iter().map(|it| (self.coarsest, *it)).collect();
        while let Some((level, cube)) = open.pop() {
            let side = texel_of(level) * INNER as f32;
            let middle = (IVec3::from(cube).as_vec3() + 0.5) * side;
            let radius = side * 0.866_025_4;
            let ball = Ball { middle: matrix.transform_point3(middle), radius: radius * scale };
            if !eye.sight.sees(ball) {
                continue;
            }
            // Metres of the model in a pixel, where the cube is nearest.
            let near = eye.finer / (eye.sight.pixels_of_metre(ball) * scale);
            let toward = if is_near > 0.0 { eye_at - middle } else { eye_at };
            let distance = if is_near > 0.0 { toward.length() } else { f32::INFINITY };
            let toward = toward.normalize_or_zero();
            let Some(found) = cubes.get(&(level, cube)) else { continue };
            // Without time to cut it, this level is seen for a while.
            let is_last = !found.is_cut && *left < found.triangles.len();
            // It covers whatever is not there yet, so that nobody waits for the program.
            let is_first = level == self.coarsest && !eye.is_alone;
            let mut goes_on = false;
            for (axis, facing, least) in &found.axes {
                // How much it may lean more than its middle does.
                let spread = (1.0 - least * least).max(0.0).sqrt() + radius / distance;
                let cosine = facing.dot(toward);
                if distance > radius && cosine < -spread.min(TURNED_AWAY + radius / distance) {
                    continue;
                }
                // As `pixel_width` in `made.wgsl`.
                let leans = (cosine + LEANS_MORE).clamp(0.16, 1.0).sqrt().recip();
                let wanted = level_of(near * leans * EARLY * coarser);
                let wanted = wanted.clamp(FINEST, self.coarsest);
                // Also the next level, which takes its place little by little.
                if level <= wanted + 1 || is_last || is_first {
                    let key = Key::of(self.made, level, cube, *axis);
                    let late = level - wanted;
                    let it = needed.entry(key).or_insert((late, index));
                    it.0 = it.0.max(late);
                }
                goes_on |= level > wanted;
            }
            if goes_on && !is_last {
                if !found.is_cut {
                    *left -= found.triangles.len();
                }
                self.go_into(cubes, (level, cube));
                open.extend(below((level, cube)));
            }
        }
    }
}

/// The cubes of the next level inside one.
fn below((level, cube): (i32, [i32; 3])) -> impl Iterator<Item = (i32, [i32; 3])> {
    (0..8).map(move |it| {
        let step = IVec3::new(it & 1, it >> 1 & 1, it >> 2);
        (level - 1, (IVec3::from(cube) * 2 + step).to_array())
    })
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    let corner =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm16x4];
    let target = |format| {
        Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("tiles"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_of_tile"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: crate::models::BYTES_PER_VERTEX,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &corner,
            })],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("tile"),
            compilation_options: Default::default(),
            targets: &[target(COLOR), target(LOOK)],
        }),
        multiview_mask: None,
        cache: None,
    })
}
