use serde::{Deserialize, Serialize};

/// Most cells of a [`Grid`], such as 64 x 16 x 64.
pub const MAX_GRID_CELLS: usize = 65_536;
/// Furthest from 0 that a number of a cell may be: what a graphics card keeps in 16 bits.
const MAX_NUMBER: f32 = 65_504.0;

/// Four numbers in each cell of a box, for what a material shows and the rules move: how thick smoke
/// is, how high water stands or how burnt a wall is. The material reads them with `grid_at`.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "Saved")]
pub struct Grid {
    size: [u32; 3],
    cells: Vec<[f32; 4]>,
}

/// A [`Grid`] in a saved game.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    size: [u32; 3],
    cells: Vec<[f32; 4]>,
}

impl TryFrom<Saved> for Grid {
    type Error = String;

    fn try_from(Saved { size, cells }: Saved) -> Result<Self, String> {
        let mut grid = Self::new(size).ok_or_else(|| format!("a grid cannot measure {size:?}"))?;
        if grid.cells.len() != cells.len() {
            return Err(format!("a grid of {size:?} does not have {} cells", cells.len()));
        }
        grid.cells = cells.into_iter().map(|numbers| numbers.map(kept)).collect();
        Ok(grid)
    }
}

impl Grid {
    /// All 0, with so many cells along x, y and z of the thing before it turns. `None` when there are
    /// none or more than [`MAX_GRID_CELLS`]. For something flat, one side has 1.
    pub fn new(size: [u32; 3]) -> Option<Self> {
        let count = size.iter().try_fold(1_u32, |all, side| all.checked_mul(*side))?;
        let count = usize::try_from(count).ok()?;
        let is_right = (1..=MAX_GRID_CELLS).contains(&count);
        is_right.then(|| Self { size, cells: vec![[0.0; 4]; count] })
    }

    /// How many cells it has along x, y and z.
    pub fn size(&self) -> [u32; 3] {
        self.size
    }

    /// All of them, first along x, then y and then z.
    pub fn cells(&self) -> &[[f32; 4]] {
        &self.cells
    }

    /// The numbers of a cell; nothing outside.
    pub fn get(&self, cell: [u32; 3]) -> Option<[f32; 4]> {
        self.cells.get(self.index(cell)?).copied()
    }

    /// Changes a cell. Outside, it does nothing. What is not a number is 0.
    pub fn set(&mut self, cell: [u32; 3], numbers: [f32; 4]) {
        let index = self.index(cell);
        if let Some(cell) = index.and_then(|index| self.cells.get_mut(index)) {
            *cell = numbers.map(kept);
        }
    }

    /// Changes the cells from the first on, in the order of [`cells`](Self::cells), which for all of them
    /// is much faster than one by one. Those that `numbers` does not reach stay as they are.
    pub fn set_all(&mut self, numbers: impl IntoIterator<Item = [f32; 4]>) {
        for (cell, numbers) in self.cells.iter_mut().zip(numbers) {
            *cell = numbers.map(kept);
        }
    }

    fn index(&self, [x, y, z]: [u32; 3]) -> Option<usize> {
        let [width, height, depth] = self.size;
        if x >= width || y >= height || z >= depth {
            return None;
        }
        let row = z.checked_mul(height)?.checked_add(y)?;
        usize::try_from(row.checked_mul(width)?.checked_add(x)?).ok()
    }
}

fn kept(number: f32) -> f32 {
    if number.is_nan() { 0.0 } else { number.clamp(-MAX_NUMBER, MAX_NUMBER) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_keeps_what_each_cell_is_given_and_nothing_outside() {
        let mut grid = Grid::new([4, 3, 2]).unwrap();
        grid.set([1, 2, 1], [1.0, f32::NAN, f32::INFINITY, -1.0]);
        grid.set([4, 0, 0], [5.0; 4]);
        assert_eq!(grid.get([1, 2, 1]), Some([1.0, 0.0, MAX_NUMBER, -1.0]));
        assert_eq!(grid.get([4, 0, 0]), None);
        assert_eq!(grid.cells().iter().filter(|it| **it != [0.0; 4]).count(), 1);
        assert_eq!(grid.cells().get(21), grid.get([1, 2, 1]).as_ref());
    }

    #[test]
    fn all_cells_change_at_once_and_none_is_added() {
        let mut grid = Grid::new([2, 2, 1]).unwrap();
        grid.set_all([[1.0; 4], [f32::NAN; 4], [2.0; 4]]);
        assert_eq!(grid.cells(), [[1.0; 4], [0.0; 4], [2.0; 4], [0.0; 4]]);
        grid.set_all([[3.0; 4]; 9]);
        assert_eq!(grid.cells(), [[3.0; 4]; 4]);
    }

    #[test]
    fn a_grid_has_an_end_also_in_a_saved_game() {
        for size in [[0, 1, 1], [64, 64, 17], [u32::MAX; 3]] {
            assert_eq!(Grid::new(size), None);
        }
        let mut grid = Grid::new([2, 1, 1]).unwrap();
        grid.set([1, 0, 0], [0.5; 4]);
        let saved = serde_json::to_string(&grid).unwrap();
        assert_eq!(serde_json::from_str::<Grid>(&saved).unwrap(), grid);
        for wrong in ["[3,1,1]", "[64,64,17]"] {
            assert!(serde_json::from_str::<Grid>(&saved.replace("[2,1,1]", wrong)).is_err());
        }
    }
}
