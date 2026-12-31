use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::dug::{Beside, Depths, STEP};
use crate::{Dig, DugTile, MAX_MAP_SIDE, POINTS, SURFACE, TileMap};

/// Row, column and character of a tile that is not the one of the scene.
pub type ChangedTile = (u16, u16, char);

/// The tiles of a map that the rules changed in one entity. A copy costs nothing, and so does to
/// find out that nothing changed since.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TileChanges {
    /// Name of the map that was changed. In another one they say nothing.
    map: String,
    /// In order, without two for the same place.
    #[serde(serialize_with = "write", deserialize_with = "read")]
    tiles: Arc<Vec<ChangedTile>>,
    /// The tiles that are only partly there, by row and column.
    #[serde(default, skip_serializing_if = "is_whole", with = "dug_tiles")]
    dug: Arc<DugTiles>,
    /// The first column and row, and how many of each, when the entity only has a part of the map,
    /// such as a piece that fell. Every place is then counted from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    window: Option<[u16; 4]>,
}

type DugTiles = BTreeMap<(u16, u16), Depths>;

fn is_whole(dug: &Arc<DugTiles>) -> bool {
    dug.is_empty()
}

/// As a list of row, column and depths, because a name of JSON is only a text.
mod dug_tiles {
    use super::*;

    pub(super) fn serialize<S: Serializer>(dug: &Arc<DugTiles>, to: S) -> Result<S::Ok, S::Error> {
        to.collect_seq(dug.iter().map(|((row, column), depths)| (row, column, depths)))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Arc<DugTiles>, D::Error> {
        let tiles = Vec::<(u16, u16, Depths)>::deserialize(from)?;
        if tiles.iter().any(|it| usize::from(it.0.max(it.1)) >= MAX_MAP_SIDE) {
            return Err(serde::de::Error::custom("a dug tile is outside"));
        }
        Ok(Arc::new(tiles.into_iter().map(|(row, column, it)| ((row, column), it)).collect()))
    }
}

impl TileChanges {
    /// Whether every tile is the one of the scene.
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty() && self.dug.is_empty() && self.window.is_none()
    }

    /// Whether every tile of the map called `name` is the one of the scene.
    pub fn is_first(&self, name: &str) -> bool {
        self.map != name || self.is_empty()
    }

    /// The part of its map that the entity has, as [`TileChanges::window`] says.
    pub(crate) fn of_window(name: &str, window: [u16; 4]) -> Self {
        Self { map: name.to_string(), window: Some(window), ..Self::default() }
    }

    /// The first column and row, and how many of each, when the entity only has a part of the map.
    pub fn window(&self) -> Option<[u16; 4]> {
        self.window
    }

    /// The map as the entity has it, which may be only a part of it. All the rest of what this type
    /// does is with this one.
    pub fn seen<'a>(&self, map: &'a TileMap) -> Cow<'a, TileMap> {
        let Some(window) = self.window else { return Cow::Borrowed(map) };
        let [left, top, columns, rows] = window.map(usize::from);
        let row = |it: &String| it.chars().skip(left).take(columns).collect();
        let rows = map.rows.iter().skip(top).take(rows).map(row).collect();
        Cow::Owned(TileMap { rows, ..map.clone() })
    }

    /// Counts the window from the first place of the map, when it was counted from another one.
    pub fn move_window(&mut self, [first_column, first_row, ..]: [u16; 4]) {
        if let Some([left, top, ..]) = &mut self.window {
            *left = left.saturating_add(first_column);
            *top = top.saturating_add(first_row);
        }
    }

    /// Whether every tile is empty now.
    pub fn has_no_ground(&self, name: &str, map: &TileMap) -> bool {
        let (columns, rows) = map.size();
        let mut places = (0..rows).flat_map(|row| (0..columns).map(move |it| (it, row)));
        !places.any(|(column, row)| {
            self.tile(name, map, column, row).is_some_and(|it| map.animation(it).is_some())
        })
    }

    pub(crate) fn depths_of(&self, name: &str, place: (u16, u16)) -> Option<&Depths> {
        self.dug.get(&place).filter(|_| self.map == name)
    }

    pub(crate) fn set_depths(&mut self, place: (u16, u16), depths: Depths) {
        Arc::make_mut(&mut self.dug).insert(place, depths);
    }

    /// Those of the map called `name`, by rows from the top and then from left to right.
    pub fn of(&self, name: &str) -> &[ChangedTile] {
        if self.map == name { &self.tiles } else { &[] }
    }

    /// The character that is now in a place of `map`, called `name`; nothing outside it.
    pub fn tile(&self, name: &str, map: &TileMap, column: usize, row: usize) -> Option<char> {
        let first = map.tile(column, row)?;
        let tiles = self.of(name);
        let changed = tiles.binary_search_by_key(&place(column, row)?, |it| (it.0, it.1));
        Some(changed.ok().and_then(|at| tiles.get(at)).map_or(first, |it| it.2))
    }

    /// Puts `tile` in a place of `map`, called `name`. The changes of another map are forgotten.
    ///
    /// # Errors
    /// What is wrong, when the map has no such place or its `legend` no such character.
    pub fn set(
        &mut self,
        (name, map): (&str, &TileMap),
        (column, row): (usize, usize),
        tile: char,
    ) -> Result<(), String> {
        let (columns, rows) = map.size();
        let found = map.tile(column, row).zip(place(column, row));
        let (first, place) = found.ok_or_else(|| {
            format!(
                "the map `{name}` has no column {column} in row {row}: it has {columns} columns and \
                 {rows} rows, both from 0"
            )
        })?;
        if !map.knows(tile) {
            return Err(format!(
                "the `legend` of the map `{name}` has no `{tile}`: add it, or use `.` for an empty tile"
            ));
        }
        if self.map != name {
            *self = Self { map: name.to_string(), ..Self::default() };
        }
        if self.dug.contains_key(&place) {
            Arc::make_mut(&mut self.dug).remove(&place);
        }
        let known = self.tiles.binary_search_by_key(&place, |it| (it.0, it.1));
        let now = known.ok().and_then(|at| self.tiles.get(at)).map_or(first, |it| it.2);
        if now == tile {
            return Ok(());
        }
        let tiles = Arc::make_mut(&mut self.tiles);
        match known {
            Ok(at) if tile == first => drop(tiles.remove(at)),
            Ok(at) => tiles.iter_mut().skip(at).take(1).for_each(|it| it.2 = tile),
            Err(at) => tiles.insert(at, (place.0, place.1, tile)),
        }
        if self.is_empty() {
            *self = Self::default();
        }
        Ok(())
    }

    /// Takes a hole of any shape out of the ground of `map`, called `name`, whose tiles have the
    /// width and height `size`. Returns the square metres that were taken of each tile of the
    /// `legend`. A thin platform goes whole, when the hole reaches the middle of its top.
    pub fn dig(
        &mut self,
        (name, map): (&str, &TileMap),
        size: [f32; 2],
        hole: &Dig,
    ) -> BTreeMap<char, f32> {
        self.carve((name, map), size, hole, None)
    }

    /// Puts ground of one tile of the `legend` in a place of any shape, only where there is none.
    pub fn fill(
        &mut self,
        (name, map): (&str, &TileMap),
        size: [f32; 2],
        heap: &Dig,
        tile: char,
    ) -> BTreeMap<char, f32> {
        self.carve((name, map), size, heap, map.animation(tile).map(|_| tile))
    }

    fn carve(
        &mut self,
        (name, map): (&str, &TileMap),
        [width, height]: [f32; 2],
        shape: &Dig,
        filled: Option<char>,
    ) -> BTreeMap<char, f32> {
        let mut changed = BTreeMap::new();
        if !shape.is_finite() {
            return changed;
        }
        let point = [width / POINTS as f32, height / POINTS as f32];
        let shortest = point[0].min(point[1]);
        // As far as the depth of a point says how far the hole is.
        let reach = shortest * f32::from(SURFACE) / STEP;
        let (columns, rows) = map.size();
        let [low, high] = shape.bounds();
        // Negative numbers and those that are not numbers become 0.
        let first = [(low[0] - reach) / width, (low[1] - reach) / height].map(|it| it as usize);
        let last = [(high[0] + reach) / width, (high[1] + reach) / height];
        if last.iter().any(|it| it.is_nan() || *it < 0.0) {
            return changed;
        }
        let area = point[0] * point[1];
        for row in first[1]..rows.min((last[1] as usize).saturating_add(1)) {
            for column in first[0]..columns.min((last[0] as usize).saturating_add(1)) {
                let Some(tile) = self.tile(name, map, column, row) else { continue };
                let Some(place) = place(column, row) else { continue };
                let corner = [column as f32 * width, row as f32 * height];
                let is_there = map.animation(tile).is_some();
                if is_there && map.platforms.contains(tile) {
                    let top = [corner[0] + width / 2.0, corner[1]];
                    if filled.is_none() && shape.distance(top) < 0.0 {
                        self.put((name, map), (column, row), '.');
                        *changed.entry(tile).or_default() += width * height;
                    }
                    continue;
                }
                if is_there == filled.is_some() && !(is_there && self.is_dug(name, place)) {
                    continue;
                }
                let dug = self.dug.get(&place).filter(|_| self.map == name);
                let old =
                    dug.cloned().unwrap_or_else(|| Depths::all(if is_there { 255 } else { 0 }));
                let mut depths = *old.0;
                for (at, depth) in depths.iter_mut().enumerate() {
                    let (x, y) = (at % POINTS, at / POINTS);
                    let middle = [
                        corner[0] + (x as f32 + 0.5) * point[0],
                        corner[1] + (y as f32 + 0.5) * point[1],
                    ];
                    let away = shape.distance(middle) / shortest * STEP;
                    // Conversions stay between 0 and 255.
                    let surface = f32::from(SURFACE);
                    *depth = if filled.is_some() {
                        (*depth).max((surface - away).round() as u8)
                    } else {
                        (*depth).min((surface + away).round() as u8)
                    };
                }
                if depths == *old.0 {
                    continue;
                }
                let new = Depths(Arc::new(depths));
                let count = new.count();
                let moved = count.abs_diff(old.count()) as f32 * area;
                let now = filled.filter(|_| !is_there).unwrap_or(tile);
                if moved > 0.0 {
                    *changed.entry(now).or_default() += moved;
                }
                if count == 0 {
                    self.put((name, map), (column, row), '.');
                    continue;
                }
                if !is_there {
                    self.put((name, map), (column, row), now);
                }
                let is_whole = depths.iter().all(|it| *it == u8::MAX);
                if self.map != name {
                    *self = Self { map: name.to_string(), ..Self::default() };
                }
                let dug = Arc::make_mut(&mut self.dug);
                if is_whole {
                    dug.remove(&place)
                } else {
                    dug.insert(place, new)
                };
            }
        }
        changed
    }

    pub(crate) fn put(&mut self, map: (&str, &TileMap), place: (usize, usize), tile: char) {
        // The place and the character were found in the map.
        self.set(map, place, tile).unwrap_or_default();
    }

    fn is_dug(&self, name: &str, place: (u16, u16)) -> bool {
        self.map == name && self.dug.contains_key(&place)
    }

    /// Whether a point is inside the ground of `map`, called `name`. It is measured in tiles, to the
    /// right and down from the top left corner. A thin platform is not ground.
    pub fn is_solid(&self, name: &str, map: &TileMap, x: f32, y: f32) -> bool {
        self.depth(name, map, x, y) >= SURFACE
    }

    /// How deep in the ground a point is, measured as in [`TileChanges::is_solid`]: 128 at the
    /// surface that was dug, and 32 more for each sixteenth of a tile under it, up to 255. A tile
    /// that nothing dug is 255 or 0.
    pub fn depth(&self, name: &str, map: &TileMap, x: f32, y: f32) -> u8 {
        if !(x >= 0.0 && y >= 0.0) {
            return 0;
        }
        let (column, row) = (x as usize, y as usize);
        let tile = self.tile(name, map, column, row);
        if !tile.is_some_and(|it| map.animation(it).is_some() && !map.platforms.contains(it)) {
            return 0;
        }
        let dug = place(column, row).filter(|it| self.is_dug(name, *it));
        dug.and_then(|it| self.dug.get(&it)).map_or(u8::MAX, |depths| {
            let point = |at: f32, tile: usize| {
                (((at - tile as f32) * POINTS as f32) as usize).min(POINTS.saturating_sub(1))
            };
            depths.at(point(x, column), point(y, row))
        })
    }

    /// The places of the tiles of the map called `name` that are only partly there: column and row.
    pub fn dug(&self, name: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
        let dug = (self.map == name).then(|| self.dug.keys());
        dug.into_iter().flatten().map(|(row, column)| (usize::from(*column), usize::from(*row)))
    }

    /// The same tiles with the share of each that is ground: row, column and share.
    pub fn shares(&self, name: &str) -> impl Iterator<Item = (u16, u16, f32)> + '_ {
        let dug = (self.map == name).then(|| self.dug.iter());
        dug.into_iter().flatten().map(|((row, column), depths)| (*row, *column, depths.share()))
    }

    /// What is left of a tile that is only partly there; nothing for a whole or an empty one.
    pub fn dug_tile(
        &self,
        name: &str,
        map: &TileMap,
        column: usize,
        row: usize,
    ) -> Option<DugTile> {
        let own = place(column, row).filter(|_| self.map == name);
        let own = self.dug.get(&own?)?;
        Some(DugTile::new(own, |right, down| {
            let beside = column.checked_add_signed(right).zip(row.checked_add_signed(down));
            let Some((column, row)) = beside else { return Beside::Air };
            if let Some(dug) = place(column, row).and_then(|it| self.dug.get(&it)) {
                return Beside::Dug(dug.clone());
            }
            let Some(tile) = self.tile(name, map, column, row) else { return Beside::Air };
            let is_ground = |tile| map.animation(tile).is_some() && !map.platforms.contains(tile);
            match (is_ground(tile), map.tile(column, row).is_some_and(is_ground)) {
                (true, _) => Beside::All(u8::MAX),
                (false, true) => Beside::All(0),
                (false, false) => Beside::Air,
            }
        }))
    }

    /// The places that may be different in `other`, for the map called `name`. The dug tiles beside a
    /// different one are different too.
    pub fn differences(&self, other: &Self, name: &str) -> Vec<(usize, usize)> {
        let (one, two) = (self.of(name), other.of(name));
        let none = Arc::default();
        let dug = |it: &'_ Self| Arc::clone(if it.map == name { &it.dug } else { &none });
        let (one_dug, two_dug) = (dug(self), dug(other));
        let is_same_ground = Arc::ptr_eq(&one_dug, &two_dug);
        if std::ptr::eq(one, two) && is_same_ground {
            return Vec::new();
        }
        let mut found = BTreeSet::new();
        let (mut one, mut two) = (one.iter().peekable(), two.iter().peekable());
        loop {
            let key = |it: &&ChangedTile| (it.0, it.1);
            let next = match (one.peek().map(key), two.peek().map(key)) {
                (Some(one), Some(two)) => one.min(two),
                (Some(only), None) | (None, Some(only)) => only,
                (None, None) => break,
            };
            let before = one.next_if(|it| key(it) == next);
            if before != two.next_if(|it| key(it) == next) {
                found.insert(next);
            }
        }
        if !is_same_ground {
            let differs = |place: &&(u16, u16)| match (one_dug.get(*place), two_dug.get(*place)) {
                (Some(one), Some(two)) => !Arc::ptr_eq(&one.0, &two.0) && one != two,
                _ => true,
            };
            found.extend(one_dug.keys().chain(two_dug.keys()).filter(differs));
        }
        if !one_dug.is_empty() || !two_dug.is_empty() {
            for (row, column) in found.clone() {
                let near = |at: u16| at.saturating_sub(1)..=at.saturating_add(1);
                let beside = near(row).flat_map(|row| near(column).map(move |it| (row, it)));
                found.extend(beside.filter(|it| two_dug.contains_key(it)));
            }
        }
        found.into_iter().map(|(row, column)| (usize::from(column), usize::from(row))).collect()
    }
}

/// Row and column.
fn place(column: usize, row: usize) -> Option<(u16, u16)> {
    Some((u16::try_from(row).ok()?, u16::try_from(column).ok()?))
}

fn write<S: Serializer>(tiles: &Arc<Vec<ChangedTile>>, to: S) -> Result<S::Ok, S::Error> {
    tiles.as_ref().serialize(to)
}

fn read<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<Vec<ChangedTile>>, D::Error> {
    let tiles = Vec::<ChangedTile>::deserialize(from)?;
    let is_inside = |it: &ChangedTile| usize::from(it.0.max(it.1)) < MAX_MAP_SIDE;
    if !tiles.iter().all(is_inside) || !tiles.is_sorted_by(|a, b| (a.0, a.1) < (b.0, b.1)) {
        return Err(serde::de::Error::custom("the changed tiles are not in order, or are outside"));
    }
    Ok(Arc::new(tiles))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]

    use super::*;

    fn map() -> TileMap {
        TileMap {
            sheet: "rock".to_string(),
            legend: ["#", "x"].map(|it| (it.to_string(), "wall".to_string())).into(),
            rows: ["#..", "..#"].map(str::to_string).into(),
            platforms: String::new(),
            rim: None,
        }
    }

    #[test]
    fn a_change_is_kept_until_the_tile_is_the_first_one_again() {
        let map = map();
        let mut changes = TileChanges::default();
        changes.set(("m", &map), (2, 0), 'x').unwrap();
        changes.set(("m", &map), (0, 0), '.').unwrap();
        assert_eq!(changes.of("m"), [(0, 0, '.'), (0, 2, 'x')]);
        assert_eq!(changes.of("other"), []);
        let tile = |changes: &TileChanges, column, row| changes.tile("m", &map, column, row);
        assert_eq!([tile(&changes, 0, 0), tile(&changes, 2, 1)], [Some('.'), Some('#')]);
        assert_eq!([tile(&changes, 3, 0), tile(&changes, 0, 2)], [None, None]);
        changes.set(("m", &map), (0, 0), '#').unwrap();
        changes.set(("m", &map), (2, 0), '.').unwrap();
        assert_eq!(changes, TileChanges::default(), "nothing is left of what is undone");
    }

    #[test]
    fn says_why_a_tile_cannot_change() {
        let map = map();
        let mut changes = TileChanges::default();
        let mut wrong = |place, tile| changes.set(("m", &map), place, tile).unwrap_err();
        assert!(wrong((3, 0), '#').contains("no column 3 in row 0: it has 3 columns and 2 rows"));
        assert!(wrong((0, 0), '?').contains("has no `?`"));
        assert!(changes.is_empty());
    }

    #[test]
    fn finds_what_is_different() {
        let map = map();
        let mut one = TileChanges::default();
        one.set(("m", &map), (1, 0), '#').unwrap();
        one.set(("m", &map), (2, 1), '.').unwrap();
        let mut two = one.clone();
        assert_eq!(one.differences(&two, "m"), []);
        two.set(("m", &map), (1, 0), 'x').unwrap();
        two.set(("m", &map), (2, 1), '#').unwrap();
        two.set(("m", &map), (0, 1), '#').unwrap();
        assert_eq!(one.differences(&two, "m"), [(1, 0), (0, 1), (2, 1)]);
        assert_eq!(one.differences(&TileChanges::default(), "m"), [(1, 0), (2, 1)]);
        assert_eq!(one.differences(&two, "other"), []);
    }

    #[test]
    fn is_read_as_it_was_written_and_never_out_of_order() {
        let mut changes = TileChanges::default();
        changes.set(("m", &map()), (1, 0), '#').unwrap();
        let text = serde_json::to_string(&changes).unwrap();
        assert_eq!(text, r##"{"map":"m","tiles":[[0,1,"#"]]}"##);
        assert_eq!(serde_json::from_str::<TileChanges>(&text).unwrap(), changes);
        for tiles in [r##"[1,0,"#"],[0,1,"#"]"##, r##"[0,1,"#"],[0,1,"x"]"##, r##"[0,1024,"#"]"##] {
            let text = format!(r#"{{"map":"m","tiles":[{tiles}]}}"#);
            assert!(serde_json::from_str::<TileChanges>(&text).is_err(), "{text}");
        }
    }
}
