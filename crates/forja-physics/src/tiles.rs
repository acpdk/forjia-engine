//! The tiles of a map as few large boxes, and which of their faces nothing can touch.

use std::collections::BTreeMap;

use forja_schema::{TileChanges, TileMap};
use glam::Vec3;

/// The first column or row of some that follow each other, and the one after the last.
type Run = (usize, usize);

/// About how many tiles a part of a map has. When a tile changes, only its part is made again, and
/// that has to fit in one tick also when no two tiles touch.
const PART: usize = 4_096;
/// How thick a platform is, as a share of its tile.
const THICK: f32 = 1.0 / 8.0;
/// How far under the top of a platform something may be and still stand on it, in tiles. What rests
/// is pushed a little inside by what it carries.
const SUNK: f32 = 0.1;
/// The same for something that goes up, which is not to be lifted before it has crossed.
const SUNK_RISING: f32 = 0.02;
/// Metres per second from which something goes up. What rests is never quite still.
const RISING: f32 = 0.1;
/// The normal of a flat side is never exactly straight.
const STRAIGHT: f32 = 1e-3;
/// In tiles, because no place is exact either. What fits exactly in a hole reaches a little under its
/// sides, and still touches the bottom.
const ABOUT: f32 = 1e-2;

/// What a tile stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Empty,
    Solid,
    /// Only what comes from above.
    Platform,
}

/// A box made of tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Block {
    columns: Run,
    rows: Run,
}

/// Some whole rows of a map.
#[derive(Clone, Default)]
struct Part {
    solid: Vec<Block>,
    platforms: Vec<Block>,
}

/// The tiles of one map with the size of one entity.
#[derive(Clone)]
pub(crate) struct Tiles {
    size: Vec3,
    tile: Vec3,
    columns: usize,
    rows: usize,
    /// Row by row.
    kinds: Vec<Kind>,
    rows_of_part: usize,
    parts: Vec<Part>,
    has_platforms: bool,
    /// What the rules changed, already in the rest.
    changes: TileChanges,
}

/// Something near a map, measured from the centre of the map and turned with it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Visitor {
    /// The lowest corner of the box around it.
    pub(crate) low: Vec3,
    /// The highest one.
    pub(crate) high: Vec3,
    /// In metres per second, seen from the map.
    pub(crate) velocity: Vec3,
}

impl Tiles {
    /// `changes` are those of the entity, and `name` is the one of `map`.
    pub(crate) fn new(name: &str, map: &TileMap, size: Vec3, changes: &TileChanges) -> Self {
        let (columns, rows) = map.size();
        let mut kinds = vec![Kind::Empty; columns.saturating_mul(rows)];
        for (text, kinds) in map.rows.iter().zip(kinds.chunks_mut(columns.max(1))) {
            for (character, kind) in text.chars().zip(kinds) {
                *kind = kind_of(map, character);
            }
        }
        let rows_of_part = PART.checked_div(columns).unwrap_or_default().max(1);
        let mut tiles = Self {
            size,
            tile: map.tile_size(size.to_array()).into(),
            columns,
            rows,
            kinds,
            rows_of_part,
            parts: Vec::new(),
            has_platforms: !map.platforms.is_empty(),
            changes: TileChanges::default(),
        };
        tiles.change(name, map, changes);
        let parts = 0..rows.div_ceil(rows_of_part);
        tiles.parts = parts.map(|part| tiles.make(part)).collect();
        tiles
    }

    /// Takes what the rules changed since the last time, and says which parts are different.
    pub(crate) fn follow(
        &mut self,
        name: &str,
        map: &TileMap,
        changes: &TileChanges,
    ) -> Vec<usize> {
        let mut changed = self.change(name, map, changes);
        changed.dedup();
        for part in &changed {
            let made = self.make(*part);
            if let Some(old) = self.parts.get_mut(*part) {
                *old = made;
            }
        }
        changed
    }

    /// The part of each tile that now stops something else, in order.
    fn change(&mut self, name: &str, map: &TileMap, changes: &TileChanges) -> Vec<usize> {
        let mut changed = Vec::new();
        for (column, row) in self.changes.differences(changes, name) {
            let kind = changes.tile(name, map, column, row).map(|it| kind_of(map, it));
            let place = self.place(column, row).and_then(|place| self.kinds.get_mut(place));
            if let Some((place, kind)) = place.zip(kind).filter(|(old, new)| **old != *new) {
                *place = kind;
                changed.extend(row.checked_div(self.rows_of_part));
            }
        }
        if !changes.of(name).is_empty() || !self.changes.is_empty() {
            self.changes = changes.clone();
        }
        changed
    }

    fn make(&self, part: usize) -> Part {
        let first = part.saturating_mul(self.rows_of_part);
        let rows = (first, first.saturating_add(self.rows_of_part).min(self.rows));
        let platforms = if self.has_platforms { self.blocks(rows, Kind::Platform) } else { vec![] };
        Part { solid: self.blocks(rows, Kind::Solid), platforms }
    }

    pub(crate) fn parts(&self) -> std::ops::Range<usize> {
        0..self.parts.len()
    }

    pub(crate) fn has_platforms(&self) -> bool {
        self.has_platforms
    }

    fn blocks_of(&self, part: usize, kind: Kind) -> &[Block] {
        let part = self.parts.get(part);
        part.map_or(&[], |it| if kind == Kind::Platform { &it.platforms } else { &it.solid })
    }

    /// Centre, measured from the one of the map, and full size of every block of a part. Together
    /// they cover each of its tiles of that kind once, or the top of it for a platform.
    pub(crate) fn boxes(&self, part: usize, kind: Kind) -> impl Iterator<Item = (Vec3, Vec3)> {
        self.blocks_of(part, kind).iter().map(move |block| {
            let first = self.corner(block.columns.0, block.rows.0);
            let mut last = self.corner(block.columns.1, block.rows.1);
            if kind == Kind::Platform {
                last.y = first.y - self.tile.y * THICK;
            }
            ((first + last) / 2.0, (last - first).abs().with_z(self.size.z))
        })
    }

    /// Where a tile has its top left corner.
    fn corner(&self, column: usize, row: usize) -> Vec3 {
        let from_top_left = self.tile * Vec3::new(column as f32, -(row as f32), 0.0);
        Vec3::new(-self.size.x, self.size.y, 0.0) / 2.0 + from_top_left
    }

    /// Whether other tiles cover the place where a solid block is touched, so that the touch is false:
    /// something slides along the side of two blocks and trips on the top or bottom of the second
    /// one. Nothing covers the left or right of a block, which has whole runs, except for what stands
    /// on a platform beside it. `point` is measured from the centre of the map, and `normal` points
    /// out of it.
    pub(crate) fn hides(
        &self,
        (part, block): (usize, usize),
        point: Vec3,
        normal: Vec3,
        visitor: Option<&Visitor>,
    ) -> bool {
        let Some(block) = self.blocks_of(part, Kind::Solid).get(block) else { return false };
        if visitor.is_some_and(|visitor| self.is_seam(block, point, normal, visitor)) {
            return true;
        }
        let Block { columns: (left, right), rows: (top, bottom) } = block;
        let from_left = (self.size.x / 2.0 + point.x) / self.tile.x;
        let from_top = self.rows_down(point.y);
        let over = if normal.y > STRAIGHT && from_top < *top as f32 + ABOUT {
            top.checked_sub(1)
        } else if normal.y < -STRAIGHT && from_top > *bottom as f32 - ABOUT {
            Some(*bottom)
        } else {
            None
        };
        over.is_some_and(|row| {
            // A negative number becomes column 0.
            [from_left - ABOUT, from_left + ABOUT].iter().all(|at| {
                let column = (*at as usize).clamp(*left, right.saturating_sub(1));
                self.kind(column, row) == Kind::Solid
            })
        })
    }

    /// Whether something that stands on a row touches the side or the corner of a block where the row
    /// goes on with other tiles: a platform beside something solid.
    fn is_seam(&self, block: &Block, point: Vec3, normal: Vec3, visitor: &Visitor) -> bool {
        let (left, right) = block.columns;
        let beside = if normal.x < -STRAIGHT {
            left.checked_sub(1)
        } else {
            (normal.x > STRAIGHT).then_some(right)
        };
        let from_top = self.rows_down(point.y);
        let row = (from_top + ABOUT).max(0.0) as usize;
        from_top - (row as f32) < SUNK
            && beside.is_some_and(|column| self.kind(column, row) != Kind::Empty)
            && self.is_over(visitor, row)
    }

    /// Whether a block of platforms stops something that touches it at `point`.
    pub(crate) fn holds(
        &self,
        (part, block): (usize, usize),
        point: Vec3,
        normal: Vec3,
        visitor: &Visitor,
    ) -> bool {
        let block = self.blocks_of(part, Kind::Platform).get(block);
        looks_up(normal)
            && block.is_some_and(|block| {
                self.is_over(visitor, block.rows.0) && !self.is_seam(block, point, normal, visitor)
            })
    }

    /// Whether something that moves for some `seconds` may stand on a platform near it. Everything
    /// else crosses them all.
    pub(crate) fn may_hold(&self, visitor: &Visitor, seconds: f32) -> bool {
        /// More tiles than what is touched is ever away.
        const NEAR: f32 = 1.0;
        let reach = visitor.velocity * seconds;
        let across = |x: f32| (self.size.x / 2.0 + x) / self.tile.x;
        // Negative numbers become 0.
        let first = (across(visitor.low.x + reach.x.min(0.0)) - NEAR) as usize;
        let last = (across(visitor.high.x + reach.x.max(0.0)) + NEAR) as usize;
        let top = (self.rows_down(visitor.low.y) - NEAR) as usize;
        let bottom = (self.rows_down(visitor.low.y + reach.y.min(0.0)) + NEAR) as usize;
        let mut rows = (top..=bottom).take_while(|row| *row < self.rows);
        rows.any(|row| {
            let mut columns = (first..=last).take_while(|column| *column < self.columns);
            self.is_over(visitor, row) && columns.any(|it| self.kind(it, row) == Kind::Platform)
        })
    }

    /// Whether something has its feet over the top of a row, or so little under it that it stands there.
    fn is_over(&self, visitor: &Visitor, row: usize) -> bool {
        let sunk = if visitor.velocity.y > RISING { SUNK_RISING } else { SUNK };
        self.rows_down(visitor.low.y) - (row as f32) < sunk
    }

    /// How many tiles a height is under the top of the map.
    fn rows_down(&self, y: f32) -> f32 {
        (self.size.y / 2.0 - y) / self.tile.y
    }

    fn place(&self, column: usize, row: usize) -> Option<usize> {
        let is_inside = column < self.columns && row < self.rows;
        is_inside.then(|| row.saturating_mul(self.columns).saturating_add(column))
    }

    fn kind(&self, column: usize, row: usize) -> Kind {
        let kind = self.place(column, row).and_then(|place| self.kinds.get(place));
        kind.copied().unwrap_or(Kind::Empty)
    }

    /// Joins the tiles of each row from the first to the one before the last, and equal rows that
    /// follow each other. Each row of platforms has its own top.
    fn blocks(&self, (first, last): Run, kind: Kind) -> Vec<Block> {
        let mut blocks = Vec::new();
        // The runs that may go on in the next row, with the row where each one started.
        let mut open: BTreeMap<Run, usize> = BTreeMap::new();
        for row in first..=last {
            let runs = if row < last { self.runs(row, kind) } else { Vec::new() };
            let mut start = |run| {
                let known = if kind == Kind::Solid { open.remove(&run) } else { None };
                known.unwrap_or(row)
            };
            let next = runs.into_iter().map(|run| (run, start(run))).collect();
            let ended = std::mem::replace(&mut open, next).into_iter();
            blocks.extend(ended.map(|(columns, top)| Block { columns, rows: (top, row) }));
        }
        blocks
    }

    /// The runs of a row, from left to right.
    fn runs(&self, row: usize, kind: Kind) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        let first = row.saturating_mul(self.columns);
        let kinds = self.kinds.iter().skip(first).take(self.columns);
        for (column, _) in kinds.enumerate().filter(|(_, it)| **it == kind) {
            let next = column.saturating_add(1);
            match runs.last_mut() {
                Some((_, end)) if *end == column => *end = next,
                _ => runs.push((column, next)),
            }
        }
        runs
    }
}

/// Whether a surface faces enough upwards to be the top of a platform.
pub(crate) fn looks_up(normal: Vec3) -> bool {
    normal.y > 0.5
}

fn kind_of(map: &TileMap, tile: char) -> Kind {
    match map.animation(tile) {
        None => Kind::Empty,
        Some(_) if map.platforms.contains(tile) => Kind::Platform,
        Some(_) => Kind::Solid,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

    use super::*;

    fn map(rows: &[&str]) -> TileMap {
        TileMap {
            sheet: "rock".to_string(),
            legend: ["#", "x", "="].map(|it| (it.to_string(), "wall".to_string())).into(),
            rows: rows.iter().map(|it| it.to_string()).collect(),
            platforms: "=".to_string(),
        }
    }

    /// Left, right, bottom and top of each block, with tiles of one metre.
    fn sides(rows: &[&str]) -> Vec<[f32; 4]> {
        sides_of(&tiles(rows), Kind::Solid)
    }

    /// With tiles of one metre.
    fn tiles(rows: &[&str]) -> Tiles {
        let map = map(rows);
        let (columns, rows) = map.size();
        let size = Vec3::new(columns as f32, rows as f32, 3.0);
        Tiles::new("m", &map, size, &TileChanges::default())
    }

    fn sides_of(tiles: &Tiles, kind: Kind) -> Vec<[f32; 4]> {
        let boxes = tiles.parts().flat_map(|part| tiles.boxes(part, kind));
        let sides = boxes.map(|(centre, size)| {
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
    fn hides_what_other_tiles_cover() {
        // Tiles of two metres. The second block is the whole floor, from x = -3 to 3.
        let tiles = Tiles::new(
            "m",
            &map(&[".#.", "###", "#.#"]),
            Vec3::new(6.0, 6.0, 1.0),
            &TileChanges::default(),
        );
        let post =
            |x, y| tiles.hides((0, 0), Vec3::new(x, y + 2.0, 0.0), Vec3::new(x, y, 0.0), None);
        assert!(!post(1.0, 0.0) && !post(-1.0, 0.0) && !post(0.0, 1.0));
        assert!(post(0.0, -1.0), "the floor covers its bottom");
        assert!(post(1.0, -1.0) && !post(1.0, 1.0));
        let top = |x| tiles.hides((0, 1), Vec3::new(x, 1.0, 0.0), Vec3::Y, None);
        assert_eq!(
            [-2.9, -1.1, -0.9, 0.9, 1.1, 2.9].map(top),
            [false, false, true, true, false, false]
        );
        assert!(!top(-0.995) && !top(1.005), "it may be the side of what stands beside the post");
        assert!(
            !tiles.hides((0, 1), Vec3::new(3.0, 1.0, 0.0), Vec3::X, None),
            "the map ends there"
        );
        assert!(
            !tiles.hides((0, 1), Vec3::new(0.0, 0.0, 0.5), Vec3::Z, None),
            "nothing covers the front"
        );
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

    #[test]
    fn platforms_are_the_top_of_their_tiles_and_each_row_has_its_own() {
        let tiles = tiles(&["#==", ".==", "..."]);
        assert_eq!(sides_of(&tiles, Kind::Solid), [[-1.5, -0.5, 0.5, 1.5]]);
        let platforms = [[-0.5, 1.5, 1.375, 1.5], [-0.5, 1.5, 0.375, 0.5]];
        assert_eq!(sides_of(&tiles, Kind::Platform), platforms);
    }

    #[test]
    fn a_platform_only_holds_what_has_its_feet_over_it() {
        // The top of the platform is at y = 0.
        let tiles = tiles(&["...", "==="]);
        let visitor = |feet: f32, speed: f32| Visitor {
            low: Vec3::new(-0.4, feet, -0.5),
            high: Vec3::new(0.4, feet + 1.0, 0.5),
            velocity: Vec3::new(0.0, speed, 0.0),
        };
        let holds = |feet, speed| {
            let visitor = visitor(feet, speed);
            let held = tiles.holds((0, 0), Vec3::ZERO, Vec3::Y, &visitor);
            assert_eq!(held, tiles.may_hold(&visitor, 0.01), "{feet} {speed}");
            held
        };
        assert!(holds(0.01, -1.0) && holds(-0.05, -1.0) && holds(-0.01, 1.0));
        assert!(!holds(-0.05, 1.0) && !holds(-0.2, -1.0) && !holds(-0.9, 0.0));
        assert!(!tiles.holds((0, 0), Vec3::ZERO, Vec3::X, &visitor(0.0, 0.0)), "nor from the side");
        assert!(!tiles.may_hold(&visitor(5.0, -1.0), 0.01), "it is too far");
        assert!(tiles.may_hold(&visitor(5.0, -400.0), 0.01), "it arrives in this step");
    }

    #[test]
    fn a_changed_tile_gives_the_same_boxes_as_a_new_map() {
        let row = |row: usize| -> String {
            (0..1_024).map(|column| [".", "#", "="][(row * 7 + column / 3) % 3]).collect()
        };
        let text: Vec<String> = (0..40).map(row).collect();
        let map = map(&text.iter().map(String::as_str).collect::<Vec<_>>());
        let size = Vec3::new(1_024.0, 40.0, 3.0);
        let mut changes = TileChanges::default();
        let mut tiles = Tiles::new("m", &map, size, &changes);
        assert_eq!(tiles.parts(), 0..10);
        for (place, tile, parts) in [
            ((5, 0), '#', vec![0]),
            ((5, 0), '=', vec![0]),
            ((5, 0), '=', vec![]),
            ((1_023, 39), '#', vec![9]),
            ((700, 16), '=', vec![4]),
            ((700, 16), '.', vec![4]),
        ] {
            changes.set(("m", &map), place, tile).unwrap();
            let changed = tiles.follow("m", &map, &changes);
            assert!(changed.is_empty() || changed == parts, "{place:?} {changed:?}");
            let new = Tiles::new("m", &map, size, &changes);
            for kind in [Kind::Solid, Kind::Platform] {
                assert_eq!(sides_of(&tiles, kind), sides_of(&new, kind));
            }
        }
        tiles.follow("m", &map, &TileChanges::default());
        let first = Tiles::new("m", &map, size, &TileChanges::default());
        assert_eq!(sides_of(&tiles, Kind::Solid), sides_of(&first, Kind::Solid));
    }
}
