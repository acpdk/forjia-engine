use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{MAX_MAP_SIDE, TileMap};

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
}

impl TileChanges {
    /// Whether every tile is the one of the scene.
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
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
            *self = Self { map: name.to_string(), tiles: Arc::default() };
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
        if tiles.is_empty() {
            *self = Self::default();
        }
        Ok(())
    }

    /// The places that may be different in `other`, for the map called `name`.
    pub fn differences(&self, other: &Self, name: &str) -> Vec<(usize, usize)> {
        let (one, two) = (self.of(name), other.of(name));
        if std::ptr::eq(one, two) {
            return Vec::new();
        }
        let mut found = Vec::new();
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
                found.push((usize::from(next.1), usize::from(next.0)));
            }
        }
        found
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
