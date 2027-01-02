use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::ops::Range;

use forja_assets::in_parallel;
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

use crate::PlacedCloth;
use crate::device::Device;
use crate::frame::to_bytes;
use crate::late::{LatePipeline, Shader};
use crate::past::Past;
use crate::sight::{Ball, Places, Sight, mark_of};
use crate::view::{Stage, Views};

/// Squares drawn along each side of a square of the cloth, so that its folds are round.
const FINER: usize = 3;
const BYTES_PER_VERTEX: u64 = 44;
const NUMBERS_PER_VERTEX: usize = 11;
const BYTES_PER_CLOTH: u64 = 12;

/// What draws a cloth with a material, and what the material reads.
pub(crate) struct Coated<'a> {
    pub(crate) pipelines: &'a BTreeMap<Stage, LatePipeline>,
    pub(crate) coats: wgpu::BindGroup,
    /// Changes with whatever may change its shadow.
    pub(crate) mark: u64,
}

/// One cloth, ready to draw.
struct Ready<'a> {
    triangles: Range<u32>,
    /// Whether it moved since the last picture.
    has_moved: bool,
    coated: Option<Coated<'a>>,
}

/// Draws cloth.
pub(crate) struct Cloths {
    layout: wgpu::PipelineLayout,
    /// Made when a scene first has cloth.
    pipelines: OnceCell<BTreeMap<Stage, LatePipeline>>,
}

/// The cloth of one picture, ready to draw.
#[derive(Default)]
pub(crate) struct Prepared<'a> {
    /// Its corners, their triangles and what each cloth is made of.
    buffers: Option<[wgpu::Buffer; 3]>,
    pub(crate) things: Places,
    cloths: Vec<Ready<'a>>,
    /// The corners of each one, to know in the next picture how they moved.
    pub(crate) points: Vec<(u64, Vec<Vec3>)>,
}

impl Prepared<'_> {
    pub(crate) fn have_moved(&self) -> bool {
        self.cloths.iter().any(|it| it.has_moved)
    }
}

impl Cloths {
    pub(crate) fn new(device: &wgpu::Device, views: &Views) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("cloths"),
            bind_group_layouts: &[Some(&views.layout)],
            immediate_size: 0,
        });
        Self { layout, pipelines: OnceCell::new() }
    }

    /// `carry` says what takes each cloth from its points to where it is drawn, and `coat` gives the
    /// material of one with its place among those drawn.
    pub(crate) fn prepare<'a>(
        &self,
        device: &Device,
        cloths: &[PlacedCloth],
        past: Option<&Past>,
        carry: impl Fn(&PlacedCloth) -> Mat4,
        coat: impl Fn(&PlacedCloth, u32) -> Option<Coated<'a>>,
    ) -> Prepared<'a> {
        let mut prepared = Prepared::default();
        let (mut vertices, mut indices, mut corners) = (Vec::new(), Vec::new(), 0_usize);
        let carried: Vec<(&PlacedCloth, Mat4)> = cloths.iter().map(|it| (it, carry(it))).collect();
        let shaped = in_parallel(&carried, |(cloth, carry)| {
            let grid = Grid::smooth(cloth, carry)?;
            let last = past.and_then(|past| past.points(cloth.item.id, &grid.points));
            let has_moved = last.is_some_and(|last| last != grid.points);
            let vertices = grid.vertices(last.unwrap_or(&grid.points));
            Some((grid, vertices, has_moved))
        });
        for (cloth, shaped) in cloths.iter().zip(shaped) {
            let Some((grid, of_cloth, has_moved)) = shaped else { continue };
            vertices.extend(of_cloth);
            let start = indices.len();
            let first = corners;
            corners = corners.saturating_add(grid.points.len());
            indices.extend(grid.triangles().map(|corner| corner.saturating_add(first)));
            let bits: Vec<[u32; 3]> =
                grid.points.iter().map(|it| it.to_array().map(f32::to_bits)).collect();
            let coated = coat(cloth, prepared.things.count());
            let mark = mark_of((bits, coated.as_ref().map(|it| it.mark)));
            prepared.things.push(&to_bytes(&cloth.item.color), Ball::of(&grid.points), mark);
            let [start, end] =
                [start, indices.len()].map(|index| u32::try_from(index).unwrap_or(u32::MAX));
            prepared.cloths.push(Ready { triangles: start..end, has_moved, coated });
            prepared.points.push((cloth.item.id, grid.points));
        }
        if prepared.cloths.is_empty() {
            return prepared;
        }
        self.pipelines.get_or_init(|| self.create_pipelines(device));
        let index = |index: usize| u32::try_from(index).unwrap_or(u32::MAX).to_le_bytes();
        let indices = indices.into_iter().map(index).collect::<Vec<_>>().into_flattened();
        let (vertex, triangle) = (wgpu::BufferUsages::VERTEX, wgpu::BufferUsages::INDEX);
        let contents =
            [(&vertices, vertex), (&indices, triangle), (&prepared.things.bytes, vertex)];
        prepared.buffers = Some(contents.map(|(contents, usage)| {
            let label = Some("cloths");
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents, usage })
        }));
        prepared
    }

    /// The first group of bindings is already there. Only what is in `sight`.
    pub(crate) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        stage: Stage,
        prepared: &Prepared<'_>,
        sight: &Sight,
    ) {
        let plain = self.pipelines.get().and_then(|it| it.get(&stage));
        let Some([vertices, indices, cloths]) = &prepared.buffers else { return };
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_vertex_buffer(1, cloths.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        for place in prepared.things.seen(0..prepared.things.count(), sight).into_iter().flatten() {
            let Some(Ready { triangles, has_moved, coated }) = prepared.cloths.get(place as usize)
            else {
                continue;
            };
            let pipeline = coated.as_ref().map_or(plain, |it| it.pipelines.get(&stage));
            let Some(pipeline) = pipeline.filter(|_| stage != Stage::Moved || *has_moved) else {
                continue;
            };
            pass.set_pipeline(pipeline);
            if let Some(coated) = coated {
                pass.set_bind_group(1, &coated.coats, &[]);
            }
            pass.draw_indexed(triangles.clone(), 0, place..place.saturating_add(1));
        }
    }

    pub(crate) fn late(&self, device: &Device, stages: &[Stage]) -> Vec<&LatePipeline> {
        let all = self.pipelines.get_or_init(|| self.create_pipelines(device));
        all.iter().filter(|(it, _)| stages.contains(it)).map(|(_, it)| it).collect()
    }

    fn create_pipelines(&self, device: &Device) -> BTreeMap<Stage, LatePipeline> {
        let shader = Shader::new(
            device,
            "cloths",
            Stage::source(concat!(
                include_str!("moved.wgsl"),
                include_str!("sheen.wgsl"),
                include_str!("surface.wgsl"),
                include_str!("sheet.wgsl"),
                include_str!("cloth.wgsl")
            )),
        );
        let stages = [
            Stage::Picture,
            Stage::Around,
            Stage::Flat,
            Stage::Room,
            Stage::Depth,
            Stage::Shadows,
            Stage::Moved,
        ];
        let late = |stage| {
            let (device, layout) = (device.clone(), self.layout.clone());
            LatePipeline::new(&shader, move |shader| {
                create_pipeline(&device, &layout, shader, stage, false)
            })
        };
        stages.map(|stage| (stage, late(stage))).into()
    }
}

/// With `has_holes` its shadow needs the shader for each pixel.
pub(crate) fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    stage: Stage,
    has_holes: bool,
) -> wgpu::RenderPipeline {
    let targets = stage.targets(None);
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("cloths"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(stage.vertex_entry_point()),
            compilation_options: stage.options(),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: BYTES_PER_VERTEX,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2
                    ],
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: BYTES_PER_CLOTH,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![4 => Float32x3],
                }),
            ],
        },
        // Both sides are seen.
        primitive: Default::default(),
        depth_stencil: stage.depth(true),
        multisample: Default::default(),
        fragment: (has_holes || !matches!(stage, Stage::Depth | Stage::Shadows)).then_some(
            wgpu::FragmentState {
                module: shader,
                entry_point: Some(stage.entry_point()),
                compilation_options: stage.options(),
                targets: &targets,
            },
        ),
        multiview_mask: None,
        cache: None,
    })
}

/// A corner of the triangles of a cloth.
#[derive(Clone, Copy, Debug)]
pub struct ClothCorner {
    /// Its place, in metres.
    pub place: Vec3,
    /// Where the cloth looks, on the side of its front.
    pub normal: Vec3,
    /// Metres along the cloth, to the right and down.
    pub along: [f32; 2],
}

/// The triangles that are drawn of a cloth, once `carry` moves its points. None if it has too few.
pub fn triangles_of_cloth(cloth: &PlacedCloth, carry: &Mat4) -> Vec<[ClothCorner; 3]> {
    let Some(grid) = Grid::smooth(cloth, carry) else { return Vec::new() };
    let mut corners = Vec::with_capacity(grid.points.len());
    grid.each_corner(|corner, _| corners.push(corner));
    let mut order = grid.triangles().filter_map(|index| corners.get(index).copied());
    std::iter::from_fn(|| Some([order.next()?, order.next()?, order.next()?])).collect()
}

/// The corners of what is drawn of a cloth, in rows.
struct Grid {
    points: Vec<Vec3>,
    row: usize,
}

impl Grid {
    /// Puts smooth curves through the points of `cloth`, once `carry` moves them.
    fn smooth(cloth: &PlacedCloth, carry: &Mat4) -> Option<Self> {
        if cloth.row < 2 || cloth.points.len() < cloth.row.saturating_mul(2) {
            return None;
        }
        let points: Vec<Vec3> =
            cloth.points.iter().map(|it| carry.transform_point3(Vec3::from(*it))).collect();
        let mut fine = Vec::new();
        for row in points.chunks_exact(cloth.row) {
            curve(row, 1, &mut fine);
        }
        let row = finer(cloth.row);
        let mut points = Vec::new();
        curve(&fine, row, &mut points);
        Some(Self { points, row })
    }

    /// Place, normal, place in the last picture and metres along the cloth of each corner.
    fn vertices(&self, last: &[Vec3]) -> Vec<u8> {
        let mut numbers = Vec::with_capacity(self.points.len().saturating_mul(NUMBERS_PER_VERTEX));
        self.each_corner(|corner, index| {
            let last = last.get(index).copied().unwrap_or(corner.place);
            for place in [corner.place, corner.normal, last] {
                numbers.extend(place.to_array());
            }
            numbers.extend(corner.along);
        });
        to_bytes(&numbers)
    }

    /// Gives every corner and its number, row by row.
    fn each_corner(&self, mut found: impl FnMut(ClothCorner, usize)) {
        let rows: Vec<&[Vec3]> = self.points.chunks_exact(self.row).collect();
        let beside = |index: usize, count: usize| {
            [index.saturating_sub(1), index.saturating_add(1).min(count.saturating_sub(1))]
        };
        // How far each column and each row is, as the first row and the first column go.
        let along = |points: Vec<Vec3>| {
            let steps = points.windows(2).map(|pair| match pair {
                [from, to] => from.distance(*to),
                _ => 0.0,
            });
            let far = steps.scan(0.0_f32, |far, step| {
                *far += step;
                Some(*far)
            });
            std::iter::once(0.0).chain(far).collect::<Vec<f32>>()
        };
        let far_across = along(rows.first().map(|row| row.to_vec()).unwrap_or_default());
        let far_down = along(rows.iter().filter_map(|row| row.first()).copied().collect());
        let mut index = 0_usize;
        for (row, down) in far_down.iter().enumerate() {
            let [above, below] = beside(row, rows.len()).map(|it| rows.get(it).copied());
            let (Some(above), Some(below), Some(own)) = (above, below, rows.get(row)) else {
                break;
            };
            for (column, (point, across)) in own.iter().zip(&far_across).enumerate() {
                let [left, right] = beside(column, self.row).map(|it| own.get(it).copied());
                let [over, under] = [above, below].map(|it| it.get(column).copied());
                let (Some(left), Some(right)) = (left, right) else { break };
                let (Some(over), Some(under)) = (over, under) else { break };
                let normal = (under - over).cross(right - left).normalize_or(Vec3::Z);
                found(ClothCorner { place: *point, normal, along: [*across, *down] }, index);
                index = index.saturating_add(1);
            }
        }
    }

    fn triangles(&self) -> impl Iterator<Item = usize> + use<> {
        let row = self.row;
        let rows = self.points.len().checked_div(row).unwrap_or_default();
        (1..rows).flat_map(move |lower| {
            let (below, above) =
                (lower.saturating_mul(row), lower.saturating_sub(1).saturating_mul(row));
            (1..row).flat_map(move |right| {
                let left = right.saturating_sub(1);
                let [a, b] = [left, right].map(|column| above.saturating_add(column));
                let [c, d] = [left, right].map(|column| below.saturating_add(column));
                [a, c, d, a, d, b]
            })
        })
    }
}

/// How many points a curve through `count` has.
fn finer(count: usize) -> usize {
    count.saturating_sub(1).saturating_mul(FINER).saturating_add(1)
}

/// Adds to `found` curves through all of `points`, with [`FINER`] steps between each two. Those that follow
/// each other in one curve are `apart` places away, so that there are as many curves side by side.
fn curve(points: &[Vec3], apart: usize, found: &mut Vec<Vec3>) {
    let rows: Vec<&[Vec3]> = points.chunks_exact(apart).collect();
    found.reserve(finer(rows.len()).saturating_mul(apart));
    for (index, pair) in rows.windows(2).enumerate() {
        let [from, to] = pair else { continue };
        let before = index.checked_sub(1).and_then(|it| rows.get(it));
        let after = rows.get(index.saturating_add(2));
        for step in 0..FINER {
            let part = step as f32 / FINER as f32;
            found.extend(from.iter().zip(*to).enumerate().map(|(at, (&from, &to))| {
                // Beyond the ends the curve goes on straight.
                let beside = |row: Option<&&[Vec3]>| row.and_then(|row| row.get(at)).copied();
                let before = beside(before).unwrap_or(from * 2.0 - to);
                let after = beside(after).unwrap_or(to * 2.0 - from);
                let (one, two) = ((to - before) / 2.0, (after - from) / 2.0);
                let bend = from * 2.0 - to * 2.0 + one + two;
                let lean = (to - from) * 3.0 - one * 2.0 - two;
                ((bend * part + lean) * part + one) * part + from
            }));
        }
    }
    found.extend(rows.last().into_iter().copied().flatten());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_goes_through_its_points_without_corners() {
        let points = [[0.0, 0.0], [1.0, 1.0], [2.0, 0.0], [3.0, 0.0]];
        let points = points.map(|[x, y]| Vec3::new(x, y, 0.0));
        let mut found = Vec::new();
        curve(&points, 1, &mut found);
        assert_eq!(found.len(), 3 * FINER + 1);
        for (index, point) in points.iter().enumerate() {
            assert!(found[index * FINER].distance(*point) < 1e-6);
        }
        let mut straight = Vec::new();
        curve(&[Vec3::ZERO, Vec3::X, Vec3::X * 2.0], 1, &mut straight);
        for (index, point) in straight.iter().enumerate() {
            assert!(point.distance(Vec3::X * index as f32 / FINER as f32) < 1e-6, "{point}");
        }
    }

    #[test]
    fn each_corner_has_its_place_normal_last_place_and_metres() {
        let points = (0..6).map(|at| [(at % 3) as f32, (at / 3) as f32, 0.0].into()).collect();
        let grid = Grid { points, row: 3 };
        let last: Vec<Vec3> = grid.points.iter().map(|it| *it - Vec3::Z).collect();
        let expected = grid.points.iter().flat_map(|it| {
            // The rows go up here and not down, so the normal looks away from the camera.
            [it.x, it.y, 0.0, 0.0, 0.0, -1.0, it.x, it.y, -1.0, it.x, it.y]
        });
        let expected: Vec<f32> = expected.collect();
        assert_eq!(expected.len(), 6 * NUMBERS_PER_VERTEX);
        assert_eq!(grid.vertices(&last), to_bytes(&expected));
    }
}
