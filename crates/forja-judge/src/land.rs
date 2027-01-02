use std::sync::Arc;

use forja_assets::Model;
use forja_schema::Heights;
use glam::{Mat4, Vec2, Vec3};

use crate::geometry::Corner;
use crate::tree::{Bounds, Boxes, Touch, Triangle};

/// Squares of a side of each block, which has a box around it.
const BLOCK: usize = 8;
/// Part of a square that a ray looks beyond those that it crosses, so that none passes between two.
const BESIDE: f32 = 0.01;

/// A ground made of heights, with two triangles for each square. A large one has millions, so only its
/// heights are kept.
pub(crate) struct Land {
    heights: Arc<Heights>,
    size: Vec3,
    color: Vec3,
    place: Mat4,
    back: Mat4,
    blocks: Boxes,
    /// Which of the things it is.
    pub(crate) owner: usize,
}

impl Land {
    pub(crate) fn new(
        heights: &Arc<Heights>,
        (model, color): (&Model, [f32; 3]),
        place: Mat4,
        owner: usize,
    ) -> Self {
        let [low, high] = model.bounds;
        let mut land = Self {
            heights: heights.clone(),
            size: high - low,
            color: color.into(),
            place,
            back: place.inverse(),
            blocks: Boxes::new(&[]),
            owner,
        };
        let [columns, rows] = land.squares();
        let across = columns.div_ceil(BLOCK);
        let bounds = |block: usize| {
            let [column, row] = [block % across * BLOCK, block / across * BLOCK];
            let mut bounds = Bounds::NONE;
            for row in row..=(row + BLOCK).min(rows) {
                for column in column..=(column + BLOCK).min(columns) {
                    let corner = land.corner(column, row);
                    bounds = bounds.with(Bounds(corner, corner));
                }
            }
            bounds
        };
        let bounds: Vec<Bounds> = (0..across * rows.div_ceil(BLOCK)).map(bounds).collect();
        land.blocks = Boxes::new(&bounds);
        land
    }

    /// Squares along x and z.
    fn squares(&self) -> [usize; 2] {
        [self.heights.columns, self.heights.rows()].map(|it| it.saturating_sub(1))
    }

    pub(crate) fn count(&self) -> usize {
        self.squares().into_iter().product::<usize>() * 2
    }

    /// A corner of a square before the ground goes to its place, as `land.wgsl` has it.
    fn corner(&self, column: usize, row: usize) -> Vec3 {
        let [columns, rows] = self.squares();
        let share = |at: usize, count: usize| at as f32 / count as f32 - 0.5;
        let height = self.heights.at(row, column);
        Vec3::new(share(column, columns), height, share(row, rows)) * self.size
    }

    fn normal(&self, column: usize, row: usize) -> Vec3 {
        let [columns, rows] = self.squares();
        let east = self.corner((column + 1).min(columns), row)
            - self.corner(column.saturating_sub(1), row);
        let south =
            self.corner(column, (row + 1).min(rows)) - self.corner(column, row.saturating_sub(1));
        south.cross(east).normalize()
    }

    /// The column and row of each corner of a triangle. A square is cut from its top right to its bottom
    /// left.
    fn grid(&self, triangle: u32) -> [[usize; 2]; 3] {
        let [columns, _] = self.squares();
        let square = triangle as usize / 2;
        let [column, row] = [square % columns, square / columns];
        let [right, below] = [[column + 1, row], [column, row + 1]];
        let first = if triangle.is_multiple_of(2) { [column, row] } else { [column + 1, row + 1] };
        if triangle.is_multiple_of(2) { [first, below, right] } else { [first, right, below] }
    }

    pub(crate) fn corners(&self, triangle: u32) -> [Corner; 3] {
        self.grid(triangle).map(|[column, row]| {
            let place = self.corner(column, row);
            Corner {
                place: self.place.transform_point3(place),
                normal: self.place.transform_vector3(self.normal(column, row)).normalize(),
                uv: Vec2::new(place.x / self.size.x, place.z / self.size.z) + 0.5,
                color: self.color.extend(1.0),
            }
        })
    }

    /// The same as in [`crate::tree::Tree`].
    pub(crate) fn touch<const ANY: bool>(
        &self,
        start: Vec3,
        toward: Vec3,
        far: f32,
        mut accepts: impl FnMut(&Touch) -> bool,
    ) -> Option<Touch> {
        let (start, toward) =
            (self.back.transform_point3(start), self.back.transform_vector3(toward));
        let squares = self.squares();
        let across = squares[0].div_ceil(BLOCK);
        let mut found = None;
        self.blocks.visit(start, toward, far, |_, block, far| {
            let block = block as usize;
            let mut nearest = far;
            let first = [block % across * BLOCK, block / across * BLOCK];
            for square in self.crossed(first, start, toward) {
                for triangle in [square * 2, square * 2 + 1] {
                    let [a, b, c] =
                        self.grid(triangle).map(|[column, row]| self.corner(column, row));
                    let flat = Triangle { corner: a, sides: [b - a, c - a] };
                    let touch = flat.touch(start, toward, nearest);
                    let touch = touch.map(|it| Touch { triangle, ..it });
                    if let Some(touch) = touch.filter(&mut accepts) {
                        nearest = if ANY { f32::NEG_INFINITY } else { touch.distance };
                        found = Some(touch);
                        if ANY {
                            return Some(nearest);
                        }
                    }
                }
            }
            (nearest < far).then_some(nearest)
        });
        found
    }

    /// The squares of a block that a ray passes over or under.
    fn crossed(&self, first: [usize; 2], start: Vec3, toward: Vec3) -> impl Iterator<Item = u32> {
        let squares = self.squares();
        let grid = Vec2::new(squares[0] as f32, squares[1] as f32);
        let size = Vec2::new(self.size.x, self.size.z);
        let from = (Vec2::new(start.x, start.z) / size + 0.5) * grid;
        let step = Vec2::new(toward.x, toward.z) / size * grid;
        let last = [0, 1].map(|it| (first[it] + BLOCK).min(squares[it]));
        (first[0]..last[0]).flat_map(move |column| {
            // Where it is over this column.
            let ends = [column as f32 - BESIDE, (column + 1) as f32 + BESIDE];
            let (enters, leaves) = if step.x == 0.0 {
                let is_over = from.x >= ends[0] && from.x <= ends[1];
                if is_over { (0.0, f32::INFINITY) } else { (1.0, 0.0) }
            } else {
                let [a, b] = ends.map(|it| (it - from.x) / step.x);
                (a.min(b).max(0.0), a.max(b))
            };
            let rows = if enters > leaves {
                first[1]..first[1]
            } else {
                let along = |distance: f32| {
                    if step.y == 0.0 { from.y } else { from.y + step.y * distance }
                };
                let [a, b] = [along(enters), along(leaves)];
                let low = (a.min(b) - BESIDE).floor().max(first[1] as f32) as usize;
                let high = (a.max(b) + BESIDE).ceil().min(last[1] as f32) as usize;
                low..high
            };
            rows.map(move |row| (row * squares[0] + column) as u32)
        })
    }
}
