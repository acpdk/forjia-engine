//! What nothing holds after a hole was dug: pieces of ground that become maps of their own.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, reason = "small fixed grids")]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use crate::dug::Depths;
use crate::{Dig, POINTS, SURFACE, TileChanges, TileMap};

/// Most tiles that a piece may reach. A larger one stays where it is.
pub const MAX_LOOSE_TILES: usize = 256;
/// Fewer points than these are dust.
const DUST: usize = 12;

/// Row and column of a tile, and which of its separate parts: from 1, or 0 for a whole tile.
type Spot = (u16, u16, u8);

/// The tiles that were looked at, with the number of the part that each point belongs to.
struct Search<'a> {
    changes: &'a TileChanges,
    name: &'a str,
    map: &'a TileMap,
    labels: BTreeMap<(u16, u16), Option<Box<[u8; POINTS * POINTS]>>>,
}

impl Search<'_> {
    /// The parts of a dug tile; nothing for a whole one.
    fn labels(&mut self, place: (u16, u16)) -> Option<&[u8; POINTS * POINTS]> {
        let dug = self.changes.depths_of(self.name, place);
        self.labels.entry(place).or_insert_with(|| dug.map(|it| Box::new(parts_of(it)))).as_deref()
    }

    /// The part of a point, or nothing where there is no ground.
    fn spot(&mut self, (row, column): (u16, u16), point: usize) -> Option<Spot> {
        let tile = self.changes.tile(self.name, self.map, column.into(), row.into())?;
        if self.map.animation(tile).is_none() || self.map.platforms.contains(tile) {
            return None;
        }
        let part =
            self.labels((row, column)).map_or(Some(0), |it| Some(it[point]).filter(|it| *it > 0));
        Some((row, column, part?))
    }

    /// The parts of the tiles around that touch one, and whether it touches a side of the map, which
    /// holds it.
    fn beside(&mut self, (row, column, part): Spot) -> (BTreeSet<Spot>, bool) {
        let own = self.labels((row, column)).copied();
        let (columns, rows) = self.map.size();
        let (mut found, mut is_held) = (BTreeSet::new(), false);
        const LAST: usize = POINTS - 1;
        for (right, down) in [(1_i16, 0_i16), (-1, 0), (0, 1), (0, -1)] {
            for at in 0..POINTS {
                let point = |x: usize, y: usize| y * POINTS + x;
                let (from, to) = match (right, down) {
                    (1, _) => (point(LAST, at), point(0, at)),
                    (-1, _) => (point(0, at), point(LAST, at)),
                    (_, 1) => (point(at, LAST), point(at, 0)),
                    _ => (point(at, 0), point(at, LAST)),
                };
                if own.is_some_and(|it| it[from] != part) {
                    continue;
                }
                let next = row.checked_add_signed(down).zip(column.checked_add_signed(right));
                let next =
                    next.filter(|it| usize::from(it.0) < rows && usize::from(it.1) < columns);
                match next {
                    Some(next) => found.extend(self.spot(next, to)),
                    // Nothing holds it from the sky.
                    None => is_held |= down != -1 && self.changes.window().is_none(),
                }
            }
        }
        (found, is_held)
    }
}

/// Numbers from 1 the parts of the ground of a tile that do not touch.
fn parts_of(depths: &Depths) -> [u8; POINTS * POINTS] {
    let mut parts = [0; POINTS * POINTS];
    let mut count = 0_u8;
    for first in 0..parts.len() {
        if depths.0[first] < SURFACE || parts[first] != 0 {
            continue;
        }
        // There are at most 128 of them.
        count += 1;
        parts[first] = count;
        let mut left = vec![first];
        while let Some(at) = left.pop() {
            let (x, y) = (at % POINTS, at / POINTS);
            let around = [
                (x > 0).then(|| at - 1),
                (x + 1 < POINTS).then_some(at + 1),
                at.checked_sub(POINTS),
                (y + 1 < POINTS).then_some(at + POINTS),
            ];
            for next in around.into_iter().flatten() {
                if depths.0[next] >= SURFACE && parts[next] == 0 {
                    parts[next] = count;
                    left.push(next);
                }
            }
        }
    }
    parts
}

impl TileChanges {
    /// Takes out of the ground the pieces beside `hole`, which was just dug, that touch no other
    /// ground nor the left, the right or the bottom of the map. Each one has a window of the map around
    /// it, and what is as small as dust is only taken out. `size` is that of each tile.
    pub fn take_loose(
        &mut self,
        (name, map): (&str, &TileMap),
        [width, height]: [f32; 2],
        hole: &Dig,
    ) -> Vec<TileChanges> {
        let [low, high] = hole.bounds();
        let point = [width / POINTS as f32, height / POINTS as f32];
        let (columns, rows) = map.size();
        // Two points around the hole. Conversions stay between 0 and the size of the map.
        let range = |axis: usize, side: f32, count: usize| {
            let first = ((low[axis] - point[axis] * 2.0) / side) as usize;
            let last = ((high[axis] + point[axis] * 2.0) / side).max(-1.0) + 1.0;
            first..(last as usize).min(count)
        };
        let before = self.clone();
        let mut search = Search { changes: &before, name, map, labels: BTreeMap::new() };
        let mut seen: BTreeSet<Spot> = BTreeSet::new();
        let mut found = Vec::new();
        for row in range(1, height, rows) {
            for column in range(0, width, columns) {
                let Some(place) = u16::try_from(row).ok().zip(u16::try_from(column).ok()) else {
                    continue;
                };
                let parts = search.labels(place).map(|it| it.iter().copied().max().unwrap_or(0));
                let starts: Vec<Spot> = match parts {
                    Some(last) => (1..=last).map(|part| (place.0, place.1, part)).collect(),
                    None => search.spot(place, 0).into_iter().collect(),
                };
                for start in starts {
                    if seen.contains(&start) {
                        continue;
                    }
                    let mut piece = BTreeSet::from([start]);
                    let mut next = VecDeque::from([start]);
                    let mut is_held = false;
                    while let Some(spot) = next.pop_front() {
                        let (beside, holds) = search.beside(spot);
                        // What was seen before and is not in this piece was held.
                        is_held |= holds
                            || piece.len() > MAX_LOOSE_TILES
                            || beside.iter().any(|it| seen.contains(it) && !piece.contains(it));
                        if is_held {
                            break;
                        }
                        next.extend(beside.into_iter().filter(|it| piece.insert(*it)));
                    }
                    seen.extend(piece.iter().copied());
                    if !is_held {
                        found.push(piece);
                    }
                }
            }
        }
        let labels = search.labels;
        found.into_iter().filter_map(|piece| self.take((name, map), &piece, &labels)).collect()
    }

    fn take(
        &mut self,
        (name, map): (&str, &TileMap),
        piece: &BTreeSet<Spot>,
        labels: &BTreeMap<(u16, u16), Option<Box<[u8; POINTS * POINTS]>>>,
    ) -> Option<TileChanges> {
        let all = |of: fn(&Spot) -> u16| {
            let low = piece.iter().map(of).min().unwrap_or(0);
            (low, piece.iter().map(of).max().unwrap_or(0) - low + 1)
        };
        let ((top, rows), (left, columns)) = (all(|it| it.0), all(|it| it.1));
        let window = [left, top, columns, rows];
        let mut tiles = TileChanges::of_window(name, window);
        let small = tiles.seen(map).into_owned();
        // Several parts of the same tile go together.
        let mut places: BTreeMap<(u16, u16), Vec<u8>> = BTreeMap::new();
        for (row, column, part) in piece {
            places.entry((*row, *column)).or_default().push(*part);
        }
        let mut points = 0_usize;
        for row in 0..rows {
            for column in 0..columns {
                if !places.contains_key(&(top + row, left + column)) {
                    tiles.put((name, &small), (column.into(), row.into()), '.');
                }
            }
        }
        for ((row, column), parts) in places {
            let place = (usize::from(column), usize::from(row));
            let tile = self.tile(name, map, place.0, place.1).unwrap_or('.');
            let own = (row - top, column - left);
            tiles.put((name, &small), (own.1.into(), own.0.into()), tile);
            let numbers = labels.get(&(row, column)).and_then(Option::as_deref);
            let old = self.depths_of(name, (row, column)).cloned();
            let Some((numbers, old)) = numbers.zip(old) else {
                points += POINTS * POINTS;
                self.put((name, map), place, '.');
                continue;
            };
            let (mut taken, mut left_there) = (*old.0, *old.0);
            for (at, number) in numbers.iter().enumerate() {
                if *number == 0 {
                    continue;
                }
                if parts.contains(number) {
                    left_there[at] = 0;
                    points += 1;
                } else {
                    taken[at] = 0;
                }
            }
            tiles.set_depths(own, Depths(Arc::new(taken)));
            let left_there = Depths(Arc::new(left_there));
            if left_there.count() == 0 {
                self.put((name, map), place, '.');
            } else {
                self.set_depths((row, column), left_there);
            }
        }
        (points >= DUST).then_some(tiles)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn what_a_cut_leaves_in_the_air_is_taken_and_nothing_else() {
        let map = TileMap {
            sheet: "rock".to_string(),
            legend: [("#".to_string(), "wall".to_string())].into(),
            rows: ["........", "..####..", "..####..", "...#....", "########"]
                .map(str::to_string)
                .into(),
            platforms: String::new(),
            rim: None,
        };
        let mut changes = TileChanges::default();
        let cut = |y: f32| Dig::Line { from: [2.5, y], to: [4.5, y], radius: 0.1 };
        changes.dig(("m", &map), [1.0, 1.0], &cut(1.5));
        assert!(
            changes.take_loose(("m", &map), [1.0, 1.0], &cut(1.5)).is_empty(),
            "one side holds"
        );
        changes.dig(("m", &map), [1.0, 1.0], &cut(3.5));
        let loose = changes.take_loose(("m", &map), [1.0, 1.0], &cut(3.5));
        let [piece] = &loose[..] else { panic!("{loose:?}") };
        assert_eq!(piece.window(), Some([2, 1, 4, 3]));
        let places = (0..3).flat_map(|row| (0..4).map(move |it| (it, row)));
        let tiles = places.filter(|(x, y)| piece.tile("m", &piece.seen(&map), *x, *y) == Some('#'));
        let whole = tiles.count() - piece.dug("m").count();
        let area = whole as f32 + piece.shares("m").map(|it| it.2).sum::<f32>();
        assert!((area - 8.0).abs() < 0.3, "{area}");
        assert!(!changes.is_solid("m", &map, 3.5, 2.5) && changes.is_solid("m", &map, 3.5, 3.9));
        let small = piece.seen(&map);
        assert_eq!(small.size(), (4, 3));
        assert!(piece.is_solid("m", &small, 1.5, 1.5) && !piece.is_solid("m", &small, 1.5, 2.9));
        let text = serde_json::to_string(piece).unwrap();
        assert_eq!(&serde_json::from_str::<TileChanges>(&text).unwrap(), piece);
    }

    #[test]
    fn what_is_too_large_or_held_stays_and_dust_goes() {
        let map = |rows: Vec<String>| TileMap {
            sheet: "rock".to_string(),
            legend: [("#".to_string(), "wall".to_string())].into(),
            rows,
            platforms: String::new(),
            rim: None,
        };
        let loose = |rows: Vec<String>, hole: Dig| {
            let map = map(rows);
            let mut changes = TileChanges::default();
            changes.dig(("m", &map), [1.0, 1.0], &hole);
            let found = changes.take_loose(("m", &map), [1.0, 1.0], &hole).len();
            (found, changes.has_no_ground("m", &map))
        };
        let post = |wide: usize, high: usize| {
            let mut rows = vec![format!(".{}.", "#".repeat(wide)); high];
            rows.push(format!(".#{}", ".".repeat(wide)));
            rows.push("#".repeat(wide + 2));
            rows
        };
        let cut = |high: f32| Dig::Line { from: [0.0, high], to: [3.0, high], radius: 0.2 };
        assert_eq!(loose(post(15, 17), cut(17.5)), (1, false), "256 tiles fall");
        assert_eq!(loose(post(16, 16), cut(16.5)), (0, false), "more do not");
        let wall = vec!["...".to_string(), "##.".to_string(), "...".to_string()];
        let middle = |x: f32| Dig::Ball { middle: [x, 1.5], radius: 0.3 };
        assert_eq!(loose(wall, middle(1.5)), (0, false), "the left side of the map holds it");
        let one = vec!["...".to_string(), ".#.".to_string(), "...".to_string()];
        assert_eq!(loose(one, Dig::Ball { middle: [1.5, 1.5], radius: 0.68 }), (0, true), "dust");
    }
}
