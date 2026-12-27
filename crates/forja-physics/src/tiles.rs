//! The tiles of a map as few large boxes, and which of their faces nothing can touch.

use std::collections::BTreeMap;

use forja_schema::TileMap;
use glam::Vec3;

/// The first column or row of some that follow each other, and the one after the last.
type Run = (usize, usize);

/// A box made of tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Block {
    columns: Run,
    rows: Run,
}

/// The tiles of one map with the size of one entity.
pub(crate) struct Tiles {
    size: Vec3,
    tile: Vec3,
    is_solid: Vec<Vec<bool>>,
    blocks: Vec<Block>,
}

impl Tiles {
    pub(crate) fn new(map: &TileMap, size: Vec3) -> Self {
        let (columns, rows) = map.size();
        let mut is_solid = vec![vec![false; columns]; rows];
        for (column, row, _) in map.tiles() {
            if let Some(cell) = is_solid.get_mut(row).and_then(|row| row.get_mut(column)) {
                *cell = true;
            }
        }
        let tile = map.tile_size(size.to_array()).into();
        Self { size, tile, is_solid, blocks: blocks(map) }
    }

    /// Centre, measured from the one of the map, and full size of every block. Together they cover
    /// each tile that is not empty once.
    pub(crate) fn boxes(&self) -> impl Iterator<Item = (Vec3, Vec3)> {
        self.blocks.iter().map(|block| {
            let first = self.corner(block.columns.0, block.rows.0);
            let last = self.corner(block.columns.1, block.rows.1);
            ((first + last) / 2.0, (last - first).abs().with_z(self.size.z))
        })
    }

    /// Where a tile has its top left corner.
    fn corner(&self, column: usize, row: usize) -> Vec3 {
        let from_top_left = self.tile * Vec3::new(column as f32, -(row as f32), 0.0);
        Vec3::new(-self.size.x, self.size.y, 0.0) / 2.0 + from_top_left
    }

    /// Whether another tile covers the place where a block is touched, so that the touch is false:
    /// something slides over where two blocks meet and trips on the side of the second one.
    /// `point` is measured from the centre of the map, and `normal` points out of it.
    pub(crate) fn hides(&self, block: usize, point: Vec3, normal: Vec3) -> bool {
        let Some(Block { columns, rows }) = self.blocks.get(block) else { return false };
        let from_left = (self.size.x / 2.0 + point.x) / self.tile.x;
        let from_top = (self.size.y / 2.0 - point.y) / self.tile.y;
        let (column, beside) = touched(*columns, from_left, normal.x);
        let (row, over) = touched(*rows, from_top, -normal.y);
        beside.is_some_and(|beside| self.is_solid(beside, row))
            || over.is_some_and(|over| self.is_solid(column, over))
    }

    /// A touch that is foreseen from further than this counts even when it is false: something so
    /// fast could go past the tile that hides it and into the block in one step.
    pub(crate) fn far(&self) -> f32 {
        self.tile.x.min(self.tile.y) / 2.0
    }

    fn is_solid(&self, column: usize, row: usize) -> bool {
        self.is_solid.get(row).and_then(|row| row.get(column)).copied().unwrap_or(false)
    }
}

/// Which tile of a run is touched, and the one outside the run that could hide it. `place` is
/// where, counted in tiles.
fn touched(run: Run, place: f32, normal: f32) -> (usize, Option<usize>) {
    /// The normal of a flat side is never exactly straight.
    const STRAIGHT: f32 = 1e-3;
    /// In tiles, because the place is not exact either.
    const AT_THE_END: f32 = 1e-2;
    let (first, end) = run;
    let last = end.saturating_sub(1);
    if normal > STRAIGHT && place > end as f32 - AT_THE_END {
        (last, Some(end))
    } else if normal < -STRAIGHT && place < first as f32 + AT_THE_END {
        (first, first.checked_sub(1))
    } else {
        // Becomes 0 when it is negative.
        ((place as usize).clamp(first, last), None)
    }
}

/// Joins the tiles of each row, and equal rows that follow each other.
fn blocks(map: &TileMap) -> Vec<Block> {
    let mut blocks = Vec::new();
    // The runs that may go on in the next row, with the row where each one started.
    let mut open: BTreeMap<Run, usize> = BTreeMap::new();
    let mut runs = runs(map);
    for row in 0..=map.size().1 {
        let runs = runs.remove(&row).unwrap_or_default();
        let next = runs.into_iter().map(|run| (run, open.remove(&run).unwrap_or(row))).collect();
        let ended = std::mem::replace(&mut open, next).into_iter();
        blocks.extend(ended.map(|(columns, top)| Block { columns, rows: (top, row) }));
    }
    blocks
}

/// The runs of every row that has some, from left to right.
fn runs(map: &TileMap) -> BTreeMap<usize, Vec<Run>> {
    let mut rows: BTreeMap<usize, Vec<Run>> = BTreeMap::new();
    for (column, row, _) in map.tiles() {
        let runs = rows.entry(row).or_default();
        let next = column.saturating_add(1);
        match runs.last_mut() {
            Some((_, end)) if *end == column => *end = next,
            _ => runs.push((column, next)),
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

    use super::*;

    fn map(rows: &[&str]) -> TileMap {
        TileMap {
            sheet: "rock".to_string(),
            legend: ["#", "x"].map(|it| (it.to_string(), "wall".to_string())).into(),
            rows: rows.iter().map(|it| it.to_string()).collect(),
        }
    }

    /// Left, right, bottom and top of each block, with tiles of one metre.
    fn sides(rows: &[&str]) -> Vec<[f32; 4]> {
        let map = map(rows);
        let (columns, rows) = map.size();
        let tiles = Tiles::new(&map, Vec3::new(columns as f32, rows as f32, 3.0));
        let sides = tiles.boxes().map(|(centre, size)| {
            assert_eq!((centre.z, size.z), (0.0, 3.0));
            let (low, high) = (centre - size / 2.0, centre + size / 2.0);
            [low.x, high.x, low.y, high.y]
        });
        sides.collect()
    }

    #[test]
    fn joins_equal_rows_and_never_cuts_a_row() {
        assert_eq!(sides(&["##", "#x", "##"]), [[-1.0, 1.0, -1.5, 1.5]]);
        // A post on a floor: the floor stays whole.
        assert_eq!(sides(&[".#.", "###"]), [[-0.5, 0.5, 0.0, 1.0], [-1.5, 1.5, -1.0, 0.0]]);
        assert_eq!(sides(&["#.#"]), [[-1.5, -0.5, -0.5, 0.5], [0.5, 1.5, -0.5, 0.5]]);
        assert_eq!(sides(&["#", ".", "#"]), [[-0.5, 0.5, 0.5, 1.5], [-0.5, 0.5, -1.5, -0.5]]);
        assert!(sides(&["..", ". "]).is_empty());
    }

    #[test]
    fn hides_the_sides_that_other_tiles_cover() {
        // Tiles of two metres. The second block is the whole floor, from x = -3 to 3.
        let tiles = Tiles::new(&map(&[".#.", "###", "#.#"]), Vec3::new(6.0, 6.0, 1.0));
        let post = |x, y| tiles.hides(0, Vec3::new(x, y + 2.0, 0.0), Vec3::new(x, y, 0.0));
        assert!(!post(1.0, 0.0) && !post(-1.0, 0.0) && !post(0.0, 1.0));
        assert!(post(0.0, -1.0), "the floor covers its bottom");
        assert!(post(1.0, -1.0) && !post(1.0, 1.0));
        let top = |x| tiles.hides(1, Vec3::new(x, 1.0, 0.0), Vec3::Y);
        assert_eq!(
            [-2.9, -1.1, -0.9, 0.9, 1.1, 2.9].map(top),
            [false, false, true, true, false, false]
        );
        assert!(!tiles.hides(1, Vec3::new(3.0, 1.0, 0.0), Vec3::X), "the map ends there");
        assert!(!tiles.hides(1, Vec3::new(0.0, 0.0, 0.5), Vec3::Z), "nothing covers the front");
    }

    #[test]
    fn covers_every_tile_once() {
        let text: Vec<String> = (0..40_usize)
            .map(|row| {
                let is_wall = |column: usize| (row * row + column * 7 + row * column / 3) % 5 < 3;
                (0..30).map(|column| if is_wall(column) { '#' } else { '.' }).collect()
            })
            .collect();
        let rows: Vec<&str> = text.iter().map(String::as_str).collect();
        let sides = sides(&rows);
        for (row, text) in rows.iter().enumerate() {
            for (column, character) in text.chars().enumerate() {
                let (x, y) = (column as f32 - 14.5, 19.5 - row as f32);
                let covers = |it: &&[f32; 4]| it[0] < x && x < it[1] && it[2] < y && y < it[3];
                let count = sides.iter().filter(covers).count();
                assert_eq!(count, usize::from(character == '#'), "{column} {row}");
            }
        }
    }
}
