//! The triangles of drawings with thickness, one body for each cell.

use std::collections::BTreeMap;
use std::ops::Range;

use glam::Vec2;
use wgpu::util::DeviceExt;

use crate::SheetArt;
use crate::frame::to_bytes;
use crate::outlines::{Outline, Outlines};

/// How far inside of its edge a side takes its colour, in pixels: the middle of the last pixel, and in a
/// smooth drawing beyond those that are half clear.
const INSIDE: f32 = 0.5;
const INSIDE_SMOOTH: f32 = 2.0;
/// The numbers of a corner, as `Body` in `sprite_thick.wgsl` has them.
const NUMBERS: usize = 7;

/// The bodies of a sheet in the graphics card.
pub(crate) struct Bodies {
    pub(crate) corners: wgpu::Buffer,
    /// Where each cell has its corners, by its number in the image.
    places: BTreeMap<u32, Range<u32>>,
}

impl Bodies {
    pub(crate) const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: size_of::<[f32; NUMBERS]>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &wgpu::vertex_attr_array![10 => Float32x3, 14 => Float32x2, 15 => Float32x2],
    };

    pub(crate) fn new(device: &wgpu::Device, art: &SheetArt) -> Self {
        let outlines = Outlines::for_bodies(art);
        let size = Vec2::from(art.sheet.cell.map(|side| side as f32));
        let inside = if art.sheet.smooth { INSIDE_SMOOTH } else { INSIDE };
        let mut numbers = Vec::new();
        let mut places = BTreeMap::new();
        let count = |numbers: &[f32]| u32::try_from(numbers.len() / NUMBERS).unwrap_or(u32::MAX);
        for cell in art.sheet.used_cells() {
            let start = count(&numbers);
            add_body(&outlines.of_cell(cell), size, inside, &mut numbers);
            places.insert(cell, start..count(&numbers));
        }
        let corners = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("bodies"),
            contents: &to_bytes(&numbers),
            usage: wgpu::BufferUsages::VERTEX,
        });
        Self { corners, places }
    }

    pub(crate) fn of_cell(&self, cell: u32) -> Range<u32> {
        self.places.get(&cell).cloned().unwrap_or_default()
    }
}

/// Adds the front, then the sides and then the back, so that from the front most of what is hidden is
/// never painted.
fn add_body(outline: &Outline, size: Vec2, inside: f32, numbers: &mut Vec<f32>) {
    let mut add = |corners: [(Vec2, f32, Vec2); 4], side: Vec2| {
        for place in [0, 1, 2, 2, 1, 3] {
            let Some((at, depth, color_at)) = corners.get(place) else { continue };
            numbers.extend([at.x, at.y, *depth, color_at.x, color_at.y, side.x, side.y]);
        }
    };
    let whole = |depth: f32| {
        [Vec2::ZERO, Vec2::Y, Vec2::X, Vec2::ONE].map(|corner| (corner, depth, corner))
    };
    add(whole(0.5), Vec2::ZERO);
    for [a, b] in &outline.edges {
        // What is opaque is at the right hand of who walks from `a` to `b`, with down as y.
        let along = ((*b - *a) * size).normalize_or_zero();
        let out = Vec2::new(along.y, -along.x);
        let color_at = |point: Vec2| point - out * inside / size;
        let corner = |point: Vec2, depth: f32| (point, depth, color_at(point));
        add([corner(*a, 0.5), corner(*a, -0.5), corner(*b, 0.5), corner(*b, -0.5)], out);
    }
    add(whole(-0.5), Vec2::ZERO);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_has_a_front_a_back_and_four_sides_that_look_away_from_it() {
        let corners = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        let edges = [0, 1, 2, 3].map(|it| [corners[it], corners[(it + 1) % 4]]).to_vec();
        let mut numbers = Vec::new();
        let outline = Outline { edges, is_closed: [true; 4] };
        add_body(&outline, Vec2::splat(4.0), INSIDE, &mut numbers);
        let (points, rest) = numbers.as_chunks::<NUMBERS>();
        assert_eq!((points.len(), rest.len()), (6 * 6, 0));
        for [x, y, depth, color_x, color_y, side_x, side_y] in points {
            assert_eq!(depth.abs(), 0.5);
            let (at, side) = (Vec2::new(*x, *y), Vec2::new(*side_x, *side_y));
            let color_at = Vec2::new(*color_x, *color_y);
            if side != Vec2::ZERO {
                assert!((at - 0.5).dot(side) > 0.0, "{at} looks to {side}");
                assert_eq!(color_at, at - side / 8.0);
            } else {
                assert_eq!(color_at, at);
            }
        }
    }
}
