use std::collections::VecDeque;
use std::sync::Arc;

use glam::{BVec3, UVec3, Vec2, Vec3};

use crate::{Alpha, Material, Mesh, Model, Texture, TextureUse, Wrap};

/// Metres of a side of a cell, unless the model is too small or too large for it.
const CELL_METRES: f32 = 0.25;
/// Fewest cells along the longest side of a model, and most of them unless it is low or thin.
const CELLS: [f32; 2] = [24.0, 96.0];
/// How much smaller the cells of a wide model get each time that there is room for more of them.
const FINER: f32 = 1.1;
/// Empty cells around the model.
const MARGIN: f32 = 1.0;
/// Points looked at along a cell of each triangle, and most of them in a model.
const POINTS_PER_CELL: f32 = 3.0;
const MAX_POINTS: f32 = 6_000_000.0;
/// No cell with this place.
const NOWHERE: u32 = u32::MAX;

/// A model as cells that know how far its surface is: what light needs to know of it from afar.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Cells along each axis.
    pub size: UVec3,
    /// Lowest corner of the first cell, in the metres of the model.
    pub corner: Vec3,
    /// Side of each cell, in the metres of the model.
    pub cell: f32,
    /// The cells, along X first, then Y and then Z.
    pub cells: Vec<FieldCell>,
}

/// What a cell of a [`Field`] knows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FieldCell {
    /// From its middle to the surface, in the metres of the model; negative inside it.
    pub distance: f32,
    /// Mean colour of the nearest surface, linear RGB.
    pub color: Vec3,
    /// Mean light that it gives, linear RGB.
    pub emissive: Vec3,
}

/// The surface in a cell, as its points added up and how many there are.
#[derive(Clone, Copy, Default)]
struct Surface {
    color: Vec3,
    emissive: Vec3,
    count: f32,
}

/// The point of the surface nearest to the middle of a cell.
#[derive(Clone, Copy)]
struct Nearest {
    place: Vec3,
    normal: Vec3,
    /// The cell that has it, or [`NOWHERE`] while none is known.
    source: u32,
}

/// The cells of a field while it is made.
struct Grid {
    size: UVec3,
    corner: Vec3,
    cell: f32,
    surfaces: Vec<Surface>,
    nearest: Vec<Nearest>,
}

impl Model {
    /// The model at rest as a [`Field`], without its see-through surfaces. Nothing when it has no other.
    pub fn field(&self) -> Option<Field> {
        let [low, high] = self.bounds;
        let extent = high - low;
        let longest = extent.max_element();
        if !(longest > 0.0 && longest.is_finite()) {
            return None;
        }
        let [fewest, most] = CELLS;
        let mut cell = longest / (longest / CELL_METRES).clamp(fewest, most);
        // One that is wide and low, as a ground, has smaller cells without having too many.
        let count =
            |cell: f32| ((extent / cell).ceil().max(Vec3::ONE) + 2.0 * MARGIN).element_product();
        // As many as a model that is as wide as it is high and deep.
        let room = Vec3::splat(most + 2.0 * MARGIN).element_product();
        while cell > CELL_METRES && count(cell / FINER) <= room {
            cell = (cell / FINER).max(CELL_METRES);
        }
        let size = (extent / cell).ceil().max(Vec3::ONE) + 2.0 * MARGIN;
        // The model stays in the middle.
        let corner = low.midpoint(high) - size * cell / 2.0;
        let size = size.as_uvec3();
        let count = size.element_product() as usize;
        let nowhere = Nearest { place: Vec3::INFINITY, normal: Vec3::ZERO, source: NOWHERE };
        let (surfaces, nearest) = (vec![Surface::default(); count], vec![nowhere; count]);
        let mut grid = Grid { size, corner, cell, surfaces, nearest };
        let meshes = || self.meshes.iter().filter(|mesh| mesh.material.alpha != Alpha::Blend);
        let area: f32 = meshes().flat_map(triangles).map(|it| area_of(it.map(|it| it.0))).sum();
        // So many triangles that the points would take too long are looked at with fewer.
        let step = (cell / POINTS_PER_CELL).max((area / MAX_POINTS).sqrt());
        for mesh in meshes() {
            grid.add(mesh, &self.textures, step);
        }
        grid.finish()
    }
}

impl Grid {
    /// Adds the surface of the triangles, as points about `step` away from each other.
    fn add(&mut self, mesh: &Mesh, textures: &[Arc<Texture>], step: f32) {
        let material = &mesh.material;
        for corners in triangles(mesh) {
            let places = corners.map(|it| it.0);
            let [a, b, c] = places;
            let normal = (b - a).cross(c - a).normalize_or_zero();
            if normal == Vec3::ZERO {
                continue;
            }
            let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
            let along = (longest / step).ceil().clamp(1.0, 4096.0);
            // Thin triangles need fewer rows than points in each row.
            let rows = (along as u32).max(1);
            for (row, column) in
                (0..rows).flat_map(|row| (0..rows.saturating_sub(row)).map(move |it| (row, it)))
            {
                let at = Vec2::new(column as f32, row as f32) + 1.0 / 3.0;
                let part = at / along;
                let weights = [1.0 - part.x - part.y, part.x, part.y];
                self.add_point(corners, weights, normal, (material, textures));
            }
        }
    }

    fn add_point(
        &mut self,
        corners: [Corner; 3],
        weights: [f32; 3],
        normal: Vec3,
        (material, textures): (&Material, &[Arc<Texture>]),
    ) {
        let (mut place, mut uv) = (Vec3::ZERO, Vec2::ZERO);
        let (mut tint, mut opacity) = (Vec3::ZERO, 0.0);
        for ((position, texture, color), weight) in corners.into_iter().zip(weights) {
            place += position * weight;
            uv += texture * weight;
            tint += color.0 * weight;
            opacity += color.1 * weight;
        }
        let read = |texture: Option<TextureUse>| color_at(texture, textures, uv);
        let base = read(material.base_texture);
        let [red, green, blue, alpha] = material.base_color;
        if matches!(material.alpha, Alpha::Mask(cutoff) if base.1 * alpha * opacity < cutoff) {
            return;
        }
        let emissive = Vec3::from(material.emissive);
        let emissive = if emissive == Vec3::ZERO {
            emissive
        } else {
            emissive * read(material.emissive_texture).0
        };
        let at = (place - self.corner) / self.cell;
        let source = self.index(at.max(Vec3::ZERO).as_uvec3());
        let Some(surface) = self.surfaces.get_mut(source as usize) else { return };
        surface.color += base.0 * Vec3::new(red, green, blue) * tint;
        surface.emissive += emissive;
        surface.count += 1.0;
        // The eight cells whose middles are around it.
        let first = (at - 0.5).max(Vec3::ZERO).as_uvec3();
        for corner in 0..8_u32 {
            let beside = UVec3::new(corner & 1, (corner >> 1) & 1, corner >> 2);
            self.offer(first.wrapping_add(beside), Nearest { place, normal, source });
        }
    }

    /// Keeps `found` for a cell if it is nearer than what it had.
    fn offer(&mut self, at: UVec3, found: Nearest) {
        let (index, middle) = (self.index(at), self.middle(at));
        if let Some(it) = self.nearest.get_mut(index as usize)
            && found.source != NOWHERE
            && (it.source == NOWHERE
                || found.place.distance_squared(middle) < it.place.distance_squared(middle))
        {
            *it = found;
        }
    }

    fn middle(&self, at: UVec3) -> Vec3 {
        self.corner + (at.as_vec3() + 0.5) * self.cell
    }

    /// Where a cell is in the list; [`NOWHERE`] when it is outside.
    fn index(&self, at: UVec3) -> u32 {
        if at.cmpge(self.size).any() {
            return NOWHERE;
        }
        let row = at.z.wrapping_mul(self.size.y).wrapping_add(at.y);
        row.wrapping_mul(self.size.x).wrapping_add(at.x)
    }

    fn places(&self) -> impl Iterator<Item = UVec3> + use<> {
        let UVec3 { x, y, z } = self.size;
        (0..z).flat_map(move |z| (0..y).flat_map(move |y| (0..x).map(move |x| UVec3::new(x, y, z))))
    }

    /// Each cell learns the nearest surface from those beside it, little by little.
    fn spread(&mut self) {
        let places: Vec<UVec3> = self.places().collect();
        let last = self.size.wrapping_sub(UVec3::ONE);
        // From each of the eight corners, looking back along each axis.
        for corner in 0..8_u32 {
            let goes_on = BVec3::new(corner & 1 == 0, corner & 2 == 0, corner & 4 == 0);
            for start in &places {
                let at = UVec3::select(goes_on, *start, last.wrapping_sub(*start));
                for axis in [UVec3::X, UVec3::Y, UVec3::Z] {
                    let before =
                        UVec3::select(goes_on, at.wrapping_sub(axis), at.wrapping_add(axis));
                    if let Some(found) = self.nearest.get(self.index(before) as usize) {
                        self.offer(at, *found);
                    }
                }
            }
        }
    }

    /// The cells without surface that air reaches from outside.
    fn open(&self) -> Vec<bool> {
        let mut open = vec![false; self.surfaces.len()];
        let mut next = VecDeque::from([UVec3::ZERO]);
        while let Some(at) = next.pop_front() {
            let index = self.index(at) as usize;
            let is_empty = self.surfaces.get(index).is_some_and(|it| it.count == 0.0);
            let Some(is_open) = open.get_mut(index).filter(|it| is_empty && !**it) else {
                continue;
            };
            *is_open = true;
            let axes = [UVec3::X, UVec3::Y, UVec3::Z];
            next.extend(axes.map(|axis| at.wrapping_add(axis)));
            next.extend(axes.map(|axis| at.wrapping_sub(axis)));
        }
        open
    }

    fn finish(mut self) -> Option<Field> {
        if self.surfaces.iter().all(|it| it.count == 0.0) {
            return None;
        }
        self.spread();
        let open = self.open();
        // Behind the nearest surface. A thin wall has another side, so that is not enough.
        let is_behind = |at: UVec3| {
            let nearest = self.nearest.get(self.index(at) as usize);
            nearest.is_some_and(|it| (self.middle(at) - it.place).dot(it.normal) < 0.0)
        };
        let has_surface =
            |at| self.surfaces.get(self.index(at) as usize).is_some_and(|it| it.count > 0.0);
        let is_solid = |at| {
            let is_closed = open.get(self.index(at) as usize) == Some(&false);
            is_closed && !has_surface(at) && is_behind(at)
        };
        let is_beside_solid = |at: UVec3| {
            let first = at.wrapping_sub(UVec3::ONE);
            let around = |it: u32| UVec3::new(it % 3, it / 3 % 3, it / 9);
            (0..27).any(|it| is_solid(first.wrapping_add(around(it))))
        };
        let cells = self.places().zip(&self.nearest).map(|(at, nearest)| {
            let distance = nearest.place.distance(self.middle(at));
            let is_inside =
                is_solid(at) || (has_surface(at) && is_behind(at) && is_beside_solid(at));
            let surface = self.surfaces.get(nearest.source as usize).copied().unwrap_or_default();
            FieldCell {
                distance: if is_inside { -distance } else { distance },
                color: surface.color / surface.count,
                emissive: surface.emissive / surface.count,
            }
        });
        let cells = cells.collect();
        Some(Field { size: self.size, corner: self.corner, cell: self.cell, cells })
    }
}

/// Place, texture, colour and opacity of a corner.
type Corner = (Vec3, Vec2, (Vec3, f32));

fn triangles(mesh: &Mesh) -> impl Iterator<Item = [Corner; 3]> + '_ {
    let corner = |index: &u32| {
        let vertex = mesh.vertices.get(*index as usize)?;
        let [r, g, b, opacity] = vertex.color.map(|it| f32::from(it) / f32::from(u16::MAX));
        Some((vertex.position, Vec2::from(vertex.uv), (Vec3::new(r, g, b), opacity)))
    };
    mesh.indices
        .as_chunks()
        .0
        .iter()
        .filter_map(move |[a, b, c]: &[u32; 3]| Some([corner(a)?, corner(b)?, corner(c)?]))
}

fn area_of([a, b, c]: [Vec3; 3]) -> f32 {
    (b - a).cross(c - a).length() / 2.0
}

/// The colour of the pixel of a texture, linear, and its opacity; white without it.
fn color_at(texture: Option<TextureUse>, textures: &[Arc<Texture>], uv: Vec2) -> (Vec3, f32) {
    let white = (Vec3::ONE, 1.0);
    let Some(texture) = texture else { return white };
    let Some(image) = textures.get(texture.index) else { return white };
    let pixel = |at: f32, side: u32, wrap: Wrap| {
        let part = match wrap {
            Wrap::Repeat => at.rem_euclid(1.0),
            Wrap::Mirror => 1.0 - (at.rem_euclid(2.0) - 1.0).abs(),
            Wrap::Clamp => at.clamp(0.0, 1.0),
        };
        ((part * side as f32) as usize).min((side as usize).saturating_sub(1))
    };
    let x = pixel(uv.x, image.width, texture.wrap_u);
    let y = pixel(uv.y, image.height, texture.wrap_v);
    let start = y.saturating_mul(image.width as usize).saturating_add(x).saturating_mul(4);
    let Some([red, green, blue, opacity]) = image.rgba.get(start..).and_then(|it| it.first_chunk())
    else {
        return white;
    };
    let [red, green, blue] = [red, green, blue].map(|it| linear(*it));
    (Vec3::new(red, green, blue), f32::from(*opacity) / 255.0)
}

/// From sRGB, near enough for a mean colour.
fn linear(channel: u8) -> f32 {
    let part = f32::from(channel) / 255.0;
    part * (part * (part * 0.305_306_01 + 0.682_171_1) + 0.012_522_878)
}

#[cfg(test)]
#[path = "field_tests.rs"]
mod tests;
