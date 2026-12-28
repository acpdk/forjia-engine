//! A sheet of cloth: rows of points joined to those beside, across, and two places away.

use forja_schema::{Cloth, Held};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use super::air::{Air, noise, normal_of, push};
use super::solids::Solids;
use super::threads::{Hold, Place, Rules, Thread, Threads, stretch};

/// Squares of a cloth, as near as whole rows allow, and the smallest side of one, in metres.
const SQUARES: f32 = 600.0;
const MIN_SQUARE: f32 = 0.02;
/// Fewest and most squares in a row and in a column.
const FEWEST: f32 = 2.0;
const MOST: f32 = 80.0;
/// Squares from one side of a fold to the other.
const FOLD: usize = 3;
/// How strongly a square keeps its corners, and how strongly silk and canvas stay flat, as
/// accelerations for each metre.
const SHEAR: f32 = 20_000.0;
const SILK: f32 = 20.0;
const CANVAS: f32 = 40_000.0;
/// Longest step, in seconds.
const STEP: f32 = 1.0 / 960.0;

/// What says how the points of a cloth are joined. Changing it hangs the cloth again.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sheet {
    width: f32,
    height: f32,
    held: Held,
    fullness: f32,
}

/// Its points in rows.
struct Grid {
    columns: usize,
    rows: usize,
    /// Metres of cloth between two columns, and between two rows.
    square: Vec2,
}

/// How the cloth moves in a tick: its settings, the way of its entity and the seconds.
type Tick<'a> = (&'a Cloth, (Place, Place), f32);

impl Sheet {
    pub(super) fn new(cloth: &Cloth, size: Vec3) -> Self {
        Self { width: size.x, height: size.y, held: cloth.held, fullness: cloth.fullness }
    }

    /// Points in each row.
    pub(super) fn row(&self) -> usize {
        self.grid().columns
    }

    /// All its points.
    pub(super) fn count(&self) -> usize {
        let Grid { columns, rows, .. } = self.grid();
        columns.saturating_mul(rows)
    }

    fn grid(&self) -> Grid {
        let width = self.width * self.fullness;
        let side = (width * self.height / SQUARES).sqrt().max(MIN_SQUARE);
        let squares = |length: f32| (length / side).round().clamp(FEWEST, MOST);
        let (across, down) = (squares(width), squares(self.height));
        Grid {
            columns: (across as usize).saturating_add(1),
            rows: (down as usize).saturating_add(1),
            square: Vec2::new(width / across, self.height / down),
        }
    }

    /// Where a point is before it falls, seen from the entity.
    fn place(&self, grid: &Grid, column: usize, row: usize) -> Vec3 {
        // Each square leans so much that they all fit in the width.
        let lean = self.fullness.max(1.0).recip();
        let deep = (1.0 - lean * lean).max(0.0).sqrt() * grid.square.x;
        let part = column.checked_rem(FOLD.saturating_mul(2)).unwrap_or_default();
        let from_side = part.min(FOLD.saturating_mul(2).saturating_sub(part)) as f32;
        Vec3::new(
            column as f32 * grid.square.x * lean - self.width / 2.0,
            self.height / 2.0 - row as f32 * grid.square.y,
            (from_side - FOLD as f32 / 2.0) * deep,
        )
    }

    pub(super) fn hang(&self, place: &Place) -> Threads {
        let grid = self.grid();
        let points = grid.places().zip(self.holds(&grid)).map(|((column, row), hold)| {
            let at = self.place(&grid, column, row);
            let is_held = matches!(hold, Hold::At(_));
            let bump = if is_held { 0.0 } else { bump(Vec2::new(at.x, at.y)) };
            place.point(at + Vec3::Z * bump)
        });
        Threads::at_rest(points.collect())
    }

    pub(super) fn stretch(&self, points: &[Vec3]) -> f32 {
        stretch(&self.grid().threads(0.0), points)
    }

    fn holds(&self, grid: &Grid) -> Vec<Hold> {
        let (right, bottom) = (grid.columns.saturating_sub(1), grid.rows.saturating_sub(1));
        let hold = |(column, row): (usize, usize)| {
            let side = if column.saturating_mul(2) <= right { 0 } else { right };
            let end = if row.saturating_mul(2) <= bottom { 0 } else { bottom };
            let (to_column, to_row) = match self.held {
                Held::Top => (column, 0),
                Held::Left => (0, row),
                Held::TopCorners => (side, 0),
                Held::Corners => (side, end),
                Held::Nothing => return None,
            };
            if (column, row) == (to_column, to_row) {
                return Some(Hold::At(self.place(grid, column, row)));
            }
            let squares = Vec2::new(column.abs_diff(to_column) as f32, row.abs_diff(to_row) as f32);
            let point = grid.index(to_column, to_row);
            Some(Hold::Near { point, length: (squares * grid.square).length() })
        };
        // What nothing holds is near itself.
        let free = |index| Hold::Near { point: index, length: f32::INFINITY };
        let places = grid.places().enumerate();
        places.map(|(index, place)| hold(place).unwrap_or(free(index))).collect()
    }

    pub(super) fn advance(
        &self,
        threads: &mut Threads,
        (cloth, way, seconds): Tick<'_>,
        (gravity, air): (Vec3, &Air),
        solids: &Solids,
    ) {
        let grid = self.grid();
        let points = &threads.points;
        let beside = |column: usize, row: usize| {
            let at = |column: usize, row: usize| points.get(grid.index(column, row)).copied();
            let right = column.saturating_add(1).min(grid.columns.saturating_sub(1));
            let below = row.saturating_add(1).min(grid.rows.saturating_sub(1));
            let across = at(right, row)? - at(column.saturating_sub(1), row)?;
            let down = at(column, below)? - at(column, row.saturating_sub(1))?;
            Some(normal_of(down, across))
        };
        let pushes = grid.places().zip(points).zip(&threads.speeds);
        let pushes = pushes.map(|(((column, row), point), speed)| {
            let normal = beside(column, row).unwrap_or_default();
            gravity + push(air.at(*point), *speed, normal, seconds)
        });
        let pushes: Vec<Vec3> = pushes.collect();
        let bend = SILK * exponential(CANVAS / SILK, cloth.stiffness);
        let rules = Rules {
            threads: &grid.threads(bend),
            holds: &self.holds(&grid),
            pushes: &pushes,
            way,
            seconds,
            step: STEP,
            solids,
        };
        threads.advance(&rules, |_, _, _| {});
    }
}

/// How far a new cloth is from flat, in metres: a flat one could not decide to which side it folds.
fn bump(at: Vec2) -> f32 {
    const HIGH: f32 = 0.004;
    const WIDE: f64 = 0.2;
    noise([f64::from(at.x) / WIDE, f64::from(at.y) / WIDE, 0.5], 4) * HIGH
}

/// `base` to the power of a share, the same on every system.
fn exponential(base: f32, share: f32) -> f32 {
    Vec3::splat(base).powf(share).x
}

impl Grid {
    fn index(&self, column: usize, row: usize) -> usize {
        row.saturating_mul(self.columns).saturating_add(column)
    }

    /// The column and the row of each point, in order.
    fn places(&self) -> impl Iterator<Item = (usize, usize)> + use<> {
        let columns = self.columns;
        (0..self.rows).flat_map(move |row| (0..columns).map(move |column| (column, row)))
    }

    /// Those that keep each square as it is, and then those that keep the cloth flat.
    fn threads(&self, bend: f32) -> Vec<Thread> {
        let to = |(column, row): (usize, usize), (right, down): (usize, usize), strength| {
            // Those across a square go one way in one and the other way in the next, so that the cloth
            // does not lean to a side.
            let is_back = right == down && column.saturating_add(row).is_multiple_of(2);
            let (end, below) = (column.saturating_add(right), row.saturating_add(down));
            if end >= self.columns || below >= self.rows {
                return None;
            }
            let (first, last) = if is_back { (end, column) } else { (column, end) };
            let length = (Vec2::new(right as f32, down as f32) * self.square).length();
            let (from, to) = (self.index(first, row), self.index(last, below));
            Some(Thread { from, to, length, strength })
        };
        let kinds = [
            ((1, 0), f32::INFINITY),
            ((0, 1), f32::INFINITY),
            ((1, 1), SHEAR),
            ((2, 0), bend),
            ((0, 2), bend),
        ];
        let of =
            |place| kinds.into_iter().filter_map(move |(way, strength)| to(place, way, strength));
        self.places().flat_map(of).collect()
    }
}
