use std::collections::BTreeMap;
use std::fmt;
use std::ops::RangeInclusive;
use std::str::FromStr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::breaks::MAX_SCENE_PIECES;
use crate::lands::MAX_COPIES;
use crate::physics::MAX_SOLID_TILES;
use crate::scene::{MAX_COORDINATE, MAX_ENTITIES, check_format, check_name};
use crate::smoke::MAX_SCENE_VOLUME;
use crate::soft::MAX_SOFT;
use crate::sprites::{MAX_MAP_SIDE, check_legend, check_rows};
use crate::unique::unique_names;
use crate::{Diagnostic, Entity, Scene};

const MIN_SIDE: f32 = 1.0;
const MAX_SIDE: f32 = 10_000.0;
/// Furthest a region is loaded, in sides of a region. It limits how many there are at once.
const MAX_DISTANCE: f32 = 16.0;
/// How far beyond a region a place is still on its edge. It is more than what is lost in rounding at
/// 100 km from the origin.
const EDGE_METRES: f32 = 0.02;
/// Most files of a map.
const MAX_FILES: usize = 1_024;

/// A map too large to have all of it in the game at once: a grid of squares, the regions, and only
/// the ones near the player are there.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Regions {
    /// Metres of each side of a region.
    #[schemars(range(min = MIN_SIDE, max = MAX_SIDE))]
    pub side: f32,
    /// A region comes when it is this many metres or less from what `around` says, measured along
    /// each axis, and goes away half a `side` farther. Use at least what the player sees, and at most 16 times `side`.
    pub distance: f32,
    /// The entity of this scene that the regions follow. Without it, or once it is removed, they
    /// follow the camera: its `target` when it is orthographic, and its `position` otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub around: Option<String>,
    /// How the grid lies in the level.
    #[serde(default)]
    pub plane: RegionPlane,
    /// Where the first character of the first row begins. On the `ground` it is the lowest x and z
    /// of the map, and on the `wall` its lowest x and highest y.
    #[serde(default)]
    pub corner: [f32; 2],
    /// The file that each character means: `{"v": "village"}` is `regions/village.json`, in a
    /// folder beside the scene. A space and a `.` are always empty. At most 1,024.
    #[serde(deserialize_with = "unique_names")]
    pub legend: BTreeMap<String, String>,
    /// The rows of the grid, all with the same number of characters: one for each region. A file
    /// may be in many places.
    #[schemars(length(min = 1, max = MAX_MAP_SIDE))]
    pub rows: Vec<String>,
    /// The entities of each file of `legend`, once [`Scene::add_region`] has read them.
    #[serde(skip)]
    files: BTreeMap<String, Vec<Entity>>,
}

/// Which axes the columns and the rows of the regions follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegionPlane {
    /// Columns go along x and rows along z, for a level seen in 3D or from above.
    #[default]
    Ground,
    /// Columns go along x and rows down along y, for a 2D level seen from the side.
    Wall,
}

/// The file of a region: what is in it, measured from its middle. The names of models, sheets, maps
/// and all the rest are the ones of the scene.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// Format version, the one of the scenes: 2.
    pub format: u32,
    /// Everything in the region. During the game `door` is `3_5.door` in the region of column 3 and
    /// row 5, both counted from 0.
    #[schemars(length(max = MAX_ENTITIES))]
    pub entities: Vec<Entity>,
}

/// The place of a region in the grid, written as `column_row`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct Cell {
    /// Counted from 0.
    pub column: u16,
    /// Counted from 0.
    pub row: u16,
}

/// Where the regions of a map are.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    side: f32,
    corner: [f32; 2],
    plane: RegionPlane,
    columns: usize,
    rows: usize,
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}", self.column, self.row)
    }
}

impl From<Cell> for String {
    fn from(cell: Cell) -> Self {
        cell.to_string()
    }
}

impl FromStr for Cell {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let read = |(column, row): (&str, &str)| {
            Some(Self { column: column.parse().ok()?, row: row.parse().ok()? })
        };
        let cell = text.split_once('_').and_then(read).filter(|cell| cell.to_string() == text);
        cell.ok_or_else(|| format!("`{text}` is not a region, such as `3_5`"))
    }
}

impl TryFrom<String> for Cell {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
    }
}

impl Regions {
    /// How many columns and rows it has.
    pub fn size(&self) -> (usize, usize) {
        (self.rows.first().map_or(0, |row| row.chars().count()), self.rows.len())
    }

    /// The name of the file of a region; nothing when it is empty or outside the grid.
    pub fn file_of(&self, cell: Cell) -> Option<&str> {
        let character = self.rows.get(usize::from(cell.row))?.chars().nth(cell.column.into())?;
        self.legend.get(&*character.encode_utf8(&mut [0; 4])).map(String::as_str)
    }

    /// What the file of a region has, measured from its middle.
    pub fn entities_of(&self, cell: Cell) -> &[Entity] {
        self.file_of(cell).and_then(|file| self.files.get(file)).map_or(&[], Vec::as_slice)
    }

    /// The entities of every file that was read, by its name.
    pub fn files(&self) -> impl Iterator<Item = (&str, &[Entity])> {
        self.files.iter().map(|(name, entities)| (name.as_str(), entities.as_slice()))
    }

    /// Where its regions are.
    pub fn grid(&self) -> Grid {
        let (columns, rows) = self.size();
        let Self { side, corner, plane, .. } = *self;
        Grid { side, corner, plane, columns, rows }
    }

    /// The distance at which a region that is there goes away. It is more than the one at which it
    /// appears, so that a player who goes back and forth does not load it again and again.
    pub fn distance_away(&self) -> f32 {
        self.distance + self.side * 0.5
    }

    /// The most that `weight` adds up to in the regions that are there at once, and where the
    /// player is then.
    pub fn most_near(&self, weight: impl Fn(&[Entity]) -> u64) -> (u64, Cell) {
        let weights: BTreeMap<&str, u64> =
            self.files.iter().map(|(name, entities)| (name.as_str(), weight(entities))).collect();
        let weight_of = |character: char| {
            let file = self.legend.get(&*character.encode_utf8(&mut [0; 4]))?;
            weights.get(file.as_str()).copied()
        };
        let (columns, rows) = self.size();
        // Each place has the sum of all that is above it and to its left.
        let mut above = vec![0_u64; columns.saturating_add(1)];
        let mut sums = vec![above.clone()];
        for text in &self.rows {
            let mut in_row = 0_u64;
            for (sum, character) in above.iter_mut().skip(1).zip(text.chars()) {
                in_row = in_row.saturating_add(weight_of(character).unwrap_or(0));
                *sum = sum.saturating_add(in_row);
            }
            sums.push(above.clone());
        }
        // The nearest whole number that fits is right for a count.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it saturates")]
        let reach = (self.distance_away() / self.side).ceil() as usize;
        let run = |at: usize, count: usize| {
            (at.saturating_sub(reach), at.saturating_add(reach).saturating_add(1).min(count))
        };
        let sum_at = |column: usize, row: usize| {
            sums.get(row).and_then(|sums| sums.get(column)).copied().unwrap_or(0)
        };
        let mut most = (0, Cell { column: 0, row: 0 });
        for row in 0..rows {
            let (top, bottom) = run(row, rows);
            for column in 0..columns {
                let (left, right) = run(column, columns);
                let all = sum_at(right, bottom).saturating_add(sum_at(left, top));
                let outside = sum_at(left, bottom).saturating_add(sum_at(right, top));
                let sum = all.saturating_sub(outside);
                if sum > most.0 {
                    most = (
                        sum,
                        Cell {
                            column: index(column as f64, columns),
                            row: index(row as f64, rows),
                        },
                    );
                }
            }
        }
        most
    }

    fn validate(&self, scene: &Scene, found: &mut Vec<Diagnostic>) {
        let mut say = |code, field: &str, message: String, fix: &str| {
            found.push(Diagnostic::new(code, format!("regions.{field}"), message, fix));
        };
        if !(MIN_SIDE..=MAX_SIDE).contains(&self.side) {
            let message = format!("{} is outside {MIN_SIDE} to {MAX_SIDE}", self.side);
            say("bad_region_side", "side", message, "Use the metres of a side, such as 100.");
            return;
        }
        let furthest = self.side * MAX_DISTANCE;
        if !(0.0..=furthest).contains(&self.distance) {
            let message = format!("{} is outside 0 to {furthest}", self.distance);
            let fix = "Use what the player sees, in metres, or a larger `side`.";
            say("bad_region_distance", "distance", message, fix);
        }
        let last =
            Cell { column: index(f64::MAX, self.size().0), row: index(f64::MAX, self.size().1) };
        let corners = [Cell { column: 0, row: 0 }, last].map(|cell| self.grid().middle_of(cell));
        let limit = MAX_COORDINATE - self.side * 0.5;
        if !corners.iter().flatten().all(|value| value.abs() <= limit) {
            let message = format!("the grid goes beyond {MAX_COORDINATE} metres from the origin");
            let fix = "Move `corner` so that the origin is in the middle of the grid, or use fewer regions.";
            say("out_of_range", "corner", message, fix);
        }
        if let Some(id) = &self.around
            && !scene.entities.iter().any(|entity| entity.id == *id)
        {
            let message = format!("`entities` of the scene has no `{id}`");
            say("unknown_entity", "around", message, "Use the id of the player, or remove it.");
        }
        if self.legend.len() > MAX_FILES {
            let message = format!("{} files, the limit is {MAX_FILES}", self.legend.len());
            say("too_many_regions", "legend", message, "Use the same file in more places.");
            return;
        }
        check_legend("regions.legend", self.legend.keys(), found);
        for file in self.legend.values() {
            check_name("regions.legend", file, found);
        }
        check_rows("regions.rows", &self.rows, &self.legend, found);
    }
}

impl Grid {
    /// The middle of a region. The axis that the grid does not have is 0.
    pub fn middle_of(&self, cell: Cell) -> [f32; 3] {
        let along = |place: u16| (f64::from(place) + 0.5) * f64::from(self.side);
        let [x, other] = self.corner.map(f64::from);
        let x = (x + along(cell.column)) as f32;
        match self.plane {
            RegionPlane::Ground => [x, 0.0, (other + along(cell.row)) as f32],
            RegionPlane::Wall => [x, (other - along(cell.row)) as f32, 0.0],
        }
    }

    /// Whether a place is in a region, or on its edge with another.
    pub fn is_in(&self, place: [f32; 3], cell: Cell) -> bool {
        let half = self.side * 0.5 + EDGE_METRES;
        let [x, y, z] = self.middle_of(cell);
        let is_near = |from: f32, to: f32| (from - to).abs() <= half;
        is_near(place[0], x)
            && match self.plane {
                RegionPlane::Ground => is_near(place[2], z),
                RegionPlane::Wall => is_near(place[1], y),
            }
    }

    /// Whether two places are within `distance` metres of each other, along each axis of the grid.
    pub fn are_near(&self, one: [f32; 3], other: [f32; 3], distance: f32) -> bool {
        let apart = |axis: usize| one.get(axis).zip(other.get(axis)).map(|(a, b)| (a - b).abs());
        let down = if self.plane == RegionPlane::Ground { 2 } else { 1 };
        [0, down].into_iter().filter_map(apart).all(|it| it <= distance)
    }

    /// The region where a place is, or the nearest one when it is outside the grid.
    pub fn cell_at(&self, place: [f32; 3]) -> Cell {
        let (column, row) = self.along(place);
        Cell { column: index(column, self.columns), row: index(row, self.rows) }
    }

    /// Whether some of the grid is within `distance` metres of a place, along each axis, and its
    /// columns and rows.
    pub fn near(
        &self,
        place: [f32; 3],
        distance: f32,
    ) -> Option<(RangeInclusive<u16>, RangeInclusive<u16>)> {
        let reach = f64::from(distance) / f64::from(self.side);
        let run = |at: f64, count: usize| {
            let is_near = at + reach >= 0.0 && at - reach <= count as f64;
            is_near.then(|| index(at - reach, count)..=index(at + reach, count))
        };
        let (column, row) = self.along(place);
        Some((run(column, self.columns)?, run(row, self.rows)?))
    }

    /// Where a place is, in columns and rows from the corner.
    fn along(&self, [x, y, z]: [f32; 3]) -> (f64, f64) {
        let [left, start] = self.corner.map(f64::from);
        let down = match self.plane {
            RegionPlane::Ground => f64::from(z) - start,
            RegionPlane::Wall => start - f64::from(y),
        };
        let side = f64::from(self.side);
        ((f64::from(x) - left) / side, down / side)
    }
}

/// The place `at` in a run of `count`, or the nearest one.
fn index(at: f64, count: usize) -> u16 {
    let last = count.saturating_sub(1).min(u16::MAX.into());
    // It is between 0 and `last`, which fits.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is clamped")]
    let place = at.floor().clamp(0.0, last as f64) as u16;
    place
}

fn sum(entities: &[Entity], count: impl Fn(&Entity) -> u64) -> u64 {
    entities.iter().map(count).fold(0, u64::saturating_add)
}

impl Scene {
    pub(crate) fn check_regions(&self, found: &mut Vec<Diagnostic>) {
        if let Some(regions) = &self.regions {
            regions.validate(self, found);
        }
    }

    /// The names of the files that [`parse_region`](crate::parse_region) has to be given.
    pub fn region_files(&self) -> Vec<String> {
        let files = self.regions.iter().flat_map(|regions| regions.legend.values().cloned());
        files.collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    }

    /// Puts what `region` has in the regions with the file `name`, once it is checked with the
    /// models and all the rest that this scene names.
    ///
    /// # Errors
    /// Its mistakes.
    pub(crate) fn add_region(&mut self, name: &str, region: Region) -> Result<(), Vec<Diagnostic>> {
        let mut found = Vec::new();
        check_format(region.format, crate::SCENE_FORMAT, &mut found);
        let Some(mut regions) = self.regions.take() else { return Ok(()) };
        let own = std::mem::replace(&mut self.entities, region.entities);
        self.check_entities(&mut found);
        let half = regions.side * 0.5;
        for (index, entity) in self.entities.iter().enumerate() {
            let [x, y, z] = entity.position;
            let other = if regions.plane == RegionPlane::Ground { z } else { y };
            if x.abs().max(other.abs()) > half {
                found.push(Diagnostic::new(
                    "outside_region",
                    format!("entities[{index}].position"),
                    format!("its centre is more than {half} metres from the middle of the region"),
                    "Measure from the middle of the region, or put it in the one beside.",
                ));
            }
        }
        for (index, _) in self.entities.iter().enumerate().filter(|(_, it)| it.pool.is_some()) {
            found.push(Diagnostic::new(
                "pool_in_region",
                format!("entities[{index}].pool"),
                "what a pool has would be lost each time that its region goes away",
                "Put the pool in `entities` of the scene.",
            ));
        }
        let entities = std::mem::replace(&mut self.entities, own);
        if found.is_empty() {
            regions.files.insert(name.to_string(), entities);
        }
        self.regions = Some(regions);
        if found.is_empty() { Ok(()) } else { Err(found) }
    }

    /// Whether too much of something may be there at once, now that every region is read.
    pub fn check_crowds(&self) -> Option<Diagnostic> {
        let soft = |it: &Entity| u64::from(it.is_soft());
        let pieces = |it: &Entity| it.breaks.as_ref().map_or(0, |breaks| breaks.pieces.into());
        // Whole cubic metres are enough for a limit of thousands.
        let smoke = |it: &Entity| it.smoke.as_ref().map_or(0, |smoke| smoke.volume.ceil() as u64);
        let copies = |it: &Entity| {
            let read = it.copies.as_ref().and_then(|name| self.copies.get(name)?.read.as_ref());
            read.map_or(0, |read| read.len() as u64)
        };
        let tiles = |all: &[Entity]| self.solid_tiles(all) as u64;
        type Count<'a> = &'a dyn Fn(&[Entity]) -> u64;
        let limits: [(_, _, _, Count<'_>); 6] = [
            ("too_many_entities", "entities", MAX_ENTITIES as u64, &|all| all.len() as u64),
            ("too_many_solid_tiles", "tiles that collide", MAX_SOLID_TILES as u64, &tiles),
            ("too_much_cloth", "cloths and hairs", MAX_SOFT as u64, &|all| sum(all, soft)),
            ("too_many_pieces", "pieces of what breaks", MAX_SCENE_PIECES.into(), &|all| {
                sum(all, pieces)
            }),
            ("too_much_smoke", "cubic metres of smoke", MAX_SCENE_VOLUME as u64, &|all| {
                sum(all, smoke)
            }),
            ("too_many_copies", "copies", MAX_COPIES as u64, &|all| sum(all, copies)),
        ];
        let regions = self.regions.as_ref()?;
        limits.into_iter().find_map(|(code, what, limit, count)| {
            let (most, cell) = regions.most_near(count);
            let all = most.saturating_add(count(&self.entities));
            (all > limit).then(|| {
                let message = format!(
                    "{all} {what} may be there when the player is in the region {cell}; the limit \
                     is {limit}"
                );
                let fix = "Use a smaller `distance`, or fewer in the regions around that one.";
                Diagnostic::new(code, "regions.distance", message, fix)
            })
        })
    }

    /// Every entity that is in a file, with its place in it: those of the scene, and those of each
    /// region once.
    pub fn all_entities(&self) -> impl Iterator<Item = (String, &Entity)> {
        let own = self.entities.iter().enumerate();
        let own = own.map(|(index, entity)| (format!("entities[{index}]"), entity));
        let files = self.regions.iter().flat_map(Regions::files);
        own.chain(files.flat_map(|(name, entities)| {
            let entities = entities.iter().enumerate();
            entities.map(move |(index, entity)| {
                (format!("regions/{name}.json: entities[{index}]"), entity)
            })
        }))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{parse_region, parse_scene};

    fn scene(change: impl Fn(&mut Value)) -> Result<Scene, Vec<Diagnostic>> {
        let mut scene = json!({
            "format": 2, "seed": 7, "background": [0, 0, 0],
            "camera": {"position": [0, 5, 5], "target": [0, 0, 0],
                       "projection": {"kind": "perspective", "fov_degrees": 60}},
            "regions": {"side": 100, "distance": 150, "around": "hero",
                        "legend": {"v": "village", "f": "forest"}, "rows": ["ffv.", "vv f"]},
            "entities": [{"id": "hero", "position": [0, 0, 0], "size": [1, 1, 1], "color": [1, 0, 0]}]
        });
        change(&mut scene["regions"]);
        parse_scene(&scene.to_string())
    }

    fn region(things: &[(&str, [f32; 3])]) -> String {
        let thing = |(id, position): &(&str, [f32; 3])| json!({"id": id, "position": position, "size": [1, 1, 1], "color": [1, 1, 1]});
        json!({"format": 2, "entities": things.iter().map(thing).collect::<Vec<_>>()}).to_string()
    }

    #[test]
    fn says_where_each_mistake_of_the_regions_is() {
        let many: BTreeMap<String, String> = (0x4e00..0x4e00 + 1_025)
            .map(|code| (char::from_u32(code).unwrap().to_string(), format!("f{code}")))
            .collect();
        let cases = [
            ("side", json!(0.5), "bad_region_side", "side"),
            ("distance", json!(1601), "bad_region_distance", "distance"),
            ("distance", json!(-1), "bad_region_distance", "distance"),
            ("around", json!("nobody"), "unknown_entity", "around"),
            ("corner", json!([99_700, 0]), "out_of_range", "corner"),
            ("legend", json!({"v": "../village", "f": "forest"}), "bad_name", "legend"),
            ("legend", json!({"v": "village", "f": "forest", ".": "sea"}), "bad_legend", "legend"),
            ("legend", json!(many), "too_many_regions", "legend"),
            ("rows", json!(["ffv.", "vv"]), "uneven_rows", "rows[1]"),
            ("rows", json!(["ffx."]), "unknown_tile", "rows[0]"),
            ("rows", json!([]), "bad_map_size", "rows"),
        ];
        for (field, value, code, path) in cases {
            let found = scene(|regions| regions[field] = value.clone()).unwrap_err();
            let found: Vec<_> = found.into_iter().map(|it| (it.code, it.path)).collect();
            assert_eq!(found, [(code, format!("regions.{path}"))], "{field}");
        }
    }

    #[test]
    fn a_region_is_checked_with_the_names_of_its_scene() {
        let mut scene = scene(|_| ()).unwrap();
        let before = scene.clone();
        assert_eq!(scene.region_files(), ["forest", "village"]);
        let mut codes = |text: &str| -> Vec<_> {
            let found = parse_region(text, "village", &mut scene).unwrap_err();
            found.into_iter().map(|it| (it.code, it.path)).collect()
        };
        let position = |index: usize| format!("entities[{index}].position");
        let outside = region(&[("a", [50.0, 900.0, -50.0]), ("b", [0.0, 0.0, 50.5])]);
        assert_eq!(codes(&outside), [("outside_region", position(1))]);
        let twice = region(&[("a", [0.0; 3]), ("a", [1.0; 3])]);
        assert_eq!(codes(&twice), [("duplicate_id", "entities[1].id".to_string())]);
        let mut unknown: Value = serde_json::from_str(&region(&[("a", [0.0; 3])])).unwrap();
        unknown["entities"][0]["model"] = json!("house");
        assert_eq!(codes(&unknown.to_string())[0].0, "unknown_model");
        unknown["seed"] = json!(3);
        assert_eq!(codes(&unknown.to_string())[0].0, "bad_shape");
        unknown["entities"][0]["model"] = json!(null);
        unknown["entities"][0]["pool"] = json!({"cell": 0.1});
        unknown.as_object_mut().unwrap().remove("seed");
        let pool = ("pool_in_region", "entities[0].pool".to_string());
        assert!(codes(&unknown.to_string()).contains(&pool), "its water would be lost");
        assert_eq!(scene, before, "a mistake leaves the scene as it was");

        let hero = region(&[("hero", [0.0; 3])]);
        parse_region(&hero, "village", &mut scene).unwrap();
        assert_eq!(scene.entities, before.entities);
        let regions = scene.regions.as_ref().unwrap();
        assert_eq!(regions.entities_of("2_0".parse().unwrap())[0].id, "hero");
        for empty in ["3_0", "2_1", "9_9", "0_0"] {
            assert!(regions.entities_of(empty.parse().unwrap()).is_empty(), "{empty}");
        }
    }

    #[test]
    fn a_place_has_its_region_on_the_ground_and_on_a_wall() {
        let grid = |plane: &str| {
            let scene = scene(|regions| {
                regions["plane"] = json!(plane);
                regions["corner"] = json!([-200, 50]);
            });
            scene.unwrap().regions.unwrap().grid()
        };
        let (ground, wall) = (grid("ground"), grid("wall"));
        let cell: Cell = "1_1".parse().unwrap();
        assert_eq!(ground.middle_of(cell), [-50.0, 0.0, 200.0]);
        assert_eq!(wall.middle_of(cell), [-50.0, -100.0, 0.0]);
        for grid in [ground, wall] {
            assert_eq!(grid.cell_at(grid.middle_of(cell)), cell);
            assert_eq!(grid.cell_at([1e9, -1e9, 1e9]), "3_1".parse().unwrap(), "the nearest");
        }
        assert_eq!(ground.near([-50.0, 0.0, 60.0], 60.0), Some((0..=2, 0..=0)));
        assert_eq!(
            ground.near([-50.0, 0.0, 251.0], 100.0),
            Some((0..=2, 1..=1)),
            "a corner beyond"
        );
        assert_eq!(ground.near([-50.0, 0.0, -51.0], 100.0), None);
    }

    #[test]
    fn counts_the_most_entities_that_are_there_at_once() {
        let rows = json!(["v..........", "v..........", "..........f", "..........."]);
        let mut scene = scene(|regions| regions["rows"] = rows.clone()).unwrap();
        let ids: Vec<String> = (0..5_100).map(|index| format!("e{index}")).collect();
        let many: Vec<_> = ids.iter().map(|id| (id.as_str(), [0.0; 3])).collect();
        parse_region(&region(&many[..5_000]), "village", &mut scene).unwrap();
        parse_region(&region(&many), "forest", &mut scene).unwrap();
        let found = scene.check_crowds().unwrap();
        assert_eq!(found.path, "regions.distance");
        assert!(found.message.starts_with("10001 entities"), "with the hero: {}", found.message);
        let log = crate::InputLog { format: 1, players: None, ticks: 100_000, spans: Vec::new() };
        let found = log.check_work(&scene).unwrap().message;
        assert!(found.starts_with("10001 entities for 100000 ticks"), "{found}");
        scene.entities.clear();
        assert_eq!(scene.check_crowds(), None, "the forest is too far to be there too");
    }

    #[test]
    fn counts_the_tiles_that_collide_and_the_cloths_that_are_there_at_once() {
        let mut scene = scene(|_| ()).unwrap();
        let whole = json!({"image": "a.png", "cell": [8, 8], "animations": {"a": {"cells": [0]}}});
        scene.sheets = serde_json::from_value(json!({"s": whole})).unwrap();
        scene.maps = serde_json::from_value(json!({"m": {"sheet": "s", "legend": {"#": "a"},
            "rows": vec!["#".repeat(1_000); 400]}}))
        .unwrap();
        scene.physics = serde_json::from_value(json!({"space": "3d"})).unwrap();
        let ground = |motion: Value| {
            json!({"format": 2, "entities": [{"id": "ground", "position": [0, 0, 0],
                "size": [100, 100, 1], "color": [1, 1, 1], "map": "m", "physics": motion}]})
            .to_string()
        };
        parse_region(&ground(json!({"motion": "fixed"})), "village", &mut scene).unwrap();
        let found = scene.check_crowds().map(|it| (it.code, it.message)).unwrap();
        assert_eq!(found.0, "too_many_solid_tiles");
        assert!(found.1.starts_with("1200000 tiles that collide"), "{}", found.1);
        parse_region(&ground(json!(null)), "village", &mut scene).unwrap();
        assert_eq!(scene.check_crowds(), None);

        let flag = |index| {
            json!({"id": format!("f{index}"), "position": [0, 0, 0], "size": [1, 1, 1],
                "color": [1, 1, 1], "cloth": {}})
        };
        let flags = json!({"format": 2, "entities": (0..6).map(flag).collect::<Vec<_>>()});
        parse_region(&flags.to_string(), "village", &mut scene).unwrap();
        let found = scene.check_crowds().map(|it| (it.code, it.message)).unwrap();
        assert_eq!(found.0, "too_much_cloth");
        assert!(found.1.starts_with("18 cloths and hairs"), "{}", found.1);

        let thing = |more: Value| {
            let mut thing = json!({"id": "thing", "position": [0, 0, 0], "size": [9, 9, 9],
                "color": [1, 1, 1]});
            thing.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!({"format": 2, "entities": [thing]}).to_string()
        };
        scene.models.insert("tree".to_string(), "tree.glb".to_string());
        let read = Some(std::sync::Arc::new(vec![[0.0, 0.0, 0.0, 0.0, 1.0]; 70_000]));
        scene.copies.insert("wood".to_string(), crate::Copies { file: "w.json".into(), read });
        let smoke = json!({"volume": 1000, "life": 9, "visibility": 1});
        for (more, code, all) in [
            (json!({"model": "tree", "copies": "wood"}), "too_many_copies", "210000 copies"),
            (json!({"smoke": smoke}), "too_much_smoke", "5000 cubic metres"),
        ] {
            parse_region(&thing(more), "village", &mut scene).unwrap();
            if code == "too_much_smoke" {
                let cell = "2_0".parse().unwrap();
                let own = scene.regions.as_ref().unwrap().entities_of(cell)[0].clone();
                scene.entities.extend([own.clone(), own]);
            }
            let found = scene.check_crowds().map(|it| (it.code, it.message)).unwrap();
            assert_eq!(found.0, code);
            assert!(found.1.starts_with(all), "{}", found.1);
        }
    }

    #[test]
    fn the_name_of_a_region_is_read_only_as_it_is_written() {
        let cell = Cell { column: 3, row: 50 };
        assert_eq!(cell.to_string().parse(), Ok(cell));
        for wrong in ["", "3", "3_", "03_5", "3_+5", "3_5_1", "3_70000", "-1_2"] {
            assert!(wrong.parse::<Cell>().is_err(), "{wrong}");
        }
    }
}
