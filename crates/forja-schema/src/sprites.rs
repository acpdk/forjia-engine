use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::check_name;
use crate::unique::unique_names;
use crate::{Diagnostic, Scene};

/// Smallest width and height of the small picture, in pixels.
pub const MIN_PICTURE_SIDE: u32 = 16;
/// Largest width and height of the small picture, in pixels.
pub const MAX_PICTURE_SIDE: u32 = 1_024;
/// Most colours of a palette.
pub const MAX_COLORS: usize = 256;
/// Most sheets of one scene.
pub const MAX_SHEETS: usize = 64;
/// Most animations of one sheet.
pub const MAX_ANIMATIONS: usize = 256;
/// Most steps of one animation.
pub const MAX_STEPS: usize = 256;
/// Largest width and height of a cell, in pixels.
pub const MAX_CELL_SIDE: u32 = 1_024;
/// Most different cells that the animations of a smooth sheet may show.
pub const MAX_SMOOTH_CELLS: usize = 256;
/// Most tile maps of one scene.
pub const MAX_MAPS: usize = 64;
/// Most columns and rows of a tile map.
pub const MAX_MAP_SIDE: usize = 1_024;
/// Longest time an animation stays in one cell, in ticks.
const MAX_TICKS_PER_CELL: u32 = 1_000_000;
/// The characters of a tile map that draw nothing.
const EMPTY: [char; 2] = [' ', '.'];

/// The size of the small picture of a pixel art game, and its colours.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pixels {
    /// Width of the small picture.
    #[schemars(range(min = MIN_PICTURE_SIDE, max = MAX_PICTURE_SIDE))]
    pub width: u32,
    /// Height of the small picture. An orthographic camera of `height` metres shows
    /// `pixels.height / camera.projection.height` pixels for each metre.
    #[schemars(range(min = MIN_PICTURE_SIDE, max = MAX_PICTURE_SIDE))]
    pub height: u32,
    /// The only colours of the picture, such as `#1a1c2c`: every pixel takes the one that looks
    /// most like it. Without them the picture may have any colour.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_COLORS), inner(regex(pattern = r"^#[0-9a-fA-F]{6}$")))]
    pub palette: Vec<String>,
}

/// A PNG image cut in cells of the same size, and the animations made with them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sheet {
    /// The PNG file, relative to the scene and with `/`. Without `smooth`, a pixel less
    /// than half opaque is not drawn and the others hide what is behind.
    pub image: String,
    /// Another PNG of the same size with the direction each pixel looks at (a normal map: red to
    /// the right, green up, blue to the front). With it the sheet receives light; without it the
    /// colours are the ones of `image`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<String>,
    /// Whether it is a drawing in high resolution instead of pixel art: its half transparent pixels
    /// are seen so, and it has no steps when it is larger or smaller than its cell or turned. Leave
    /// a clear pixel around each drawing, or its sides are cut straight.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
    /// Width and height of a cell, in pixels. Cells have numbers from 0, left to right and then
    /// top to bottom.
    #[schemars(inner(range(min = 1, max = MAX_CELL_SIDE)))]
    pub cell: [u32; 2],
    /// The animations, by name. One with a single cell is a still image.
    #[serde(deserialize_with = "unique_names")]
    #[schemars(extend("maxProperties" = MAX_ANIMATIONS))]
    pub animations: BTreeMap<String, Animation>,
}

/// Cells shown one after another.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Animation {
    /// The cells in order; one may be there several times.
    #[schemars(length(min = 1, max = MAX_STEPS))]
    pub cells: Vec<u32>,
    /// Ticks that each cell stays.
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = MAX_TICKS_PER_CELL))]
    pub ticks: u32,
    /// Whether it stops at its last cell instead of starting again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub once: bool,
    /// Makes the tiles of a map that show it join by themselves: each one gets the borders that its
    /// neighbours leave free. Each number of `cells` is then the top left one of a block of 3 x 3 cells
    /// with the drawing of a whole piece of ground: corners, sides and middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub borders: Option<Borders>,
}

/// How the tiles of an animation join with their neighbours. What is outside the map always joins.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Borders {
    /// Other animations of the sheet that leave no border beside it, such as the ore in the ground.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub joins: BTreeSet<String>,
    /// Whether the cell to the right of the top right one has the four inner corners: what is seen
    /// where only the tile across a corner is missing. Without it the middle one is seen there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inner_corners: bool,
}

/// What an entity shows of a sheet.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sprite {
    /// Name of the sheet, from `sheets`.
    pub sheet: String,
    /// Name of the animation, from the sheet.
    pub animation: String,
    /// The tick when the animation starts. Until then it shows its first cell.
    #[serde(default)]
    pub start: u64,
    /// Whether left and right change places.
    #[serde(default)]
    pub flipped: bool,
}

/// A rectangle of tiles, written as text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TileMap {
    /// Name of the sheet, from `sheets`.
    pub sheet: String,
    /// The animation of the sheet that each character means, such as `{"#": "wall"}`. A space and
    /// a `.` are always empty.
    #[serde(deserialize_with = "unique_names")]
    pub legend: BTreeMap<String, String>,
    /// The rows from top to bottom, all with the same number of characters: one for each tile.
    #[schemars(length(min = 1, max = MAX_MAP_SIDE))]
    pub rows: Vec<String>,
    /// The characters of `legend` that are thin platforms, such as `"="`. With `physics`, things
    /// stand on their top and cross them from below and from the sides.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platforms: String,
}

fn one() -> u32 {
    1
}

impl Pixels {
    /// The colours of the palette, as red, green and blue of sRGB.
    pub fn colors(&self) -> Vec<[u8; 3]> {
        self.palette.iter().filter_map(|text| read_color(text)).collect()
    }

    fn validate(&self, found: &mut Vec<Diagnostic>) {
        for (name, side) in [("width", self.width), ("height", self.height)] {
            if !(MIN_PICTURE_SIDE..=MAX_PICTURE_SIDE).contains(&side) {
                found.push(Diagnostic::new(
                    "bad_picture_size",
                    format!("pixels.{name}"),
                    format!("{side} is outside {MIN_PICTURE_SIDE} to {MAX_PICTURE_SIDE}"),
                    "Use the size of a small picture, such as 320 x 180.",
                ));
            }
        }
        if self.palette.len() > MAX_COLORS {
            found.push(Diagnostic::new(
                "too_many_colors",
                "pixels.palette",
                format!("{} colours, the limit is {MAX_COLORS}", self.palette.len()),
                "Keep fewer colours, or remove `palette` to allow all of them.",
            ));
            return;
        }
        for (index, text) in self.palette.iter().enumerate() {
            if read_color(text).is_none() {
                found.push(Diagnostic::new(
                    "bad_palette_color",
                    format!("pixels.palette[{index}]"),
                    format!("`{text}` is not `#` and six hexadecimal digits"),
                    "Write red, green and blue, such as `#1a1c2c`.",
                ));
            }
        }
    }
}

fn read_color(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.chars().all(|it| it.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([red, green, blue])
}

impl Sheet {
    /// The different cells that its animations without borders show, in order.
    pub fn used_cells(&self) -> Vec<u32> {
        let animations = self.animations.values().filter(|it| it.borders.is_none());
        let cells = animations.flat_map(|it| it.cells.iter().copied());
        cells.collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// The top left cell of the different blocks that its animations with borders show, in order, and
    /// whether each one has inner corners.
    pub fn used_blocks(&self) -> BTreeSet<(u32, bool)> {
        let borders = |it: &Animation| it.borders.as_ref().map(|borders| borders.inner_corners);
        let animations = self.animations.values().filter_map(|it| Some((it, borders(it)?)));
        animations
            .flat_map(|(it, corners)| it.cells.iter().map(move |cell| (*cell, corners)))
            .collect()
    }

    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        if !self.cell.iter().all(|side| (1..=MAX_CELL_SIDE).contains(side)) {
            found.push(Diagnostic::new(
                "bad_cell",
                format!("{path}.cell"),
                format!("each side must be between 1 and {MAX_CELL_SIDE} pixels"),
                "Use the size of one drawing of the sheet, such as [16, 16].",
            ));
        }
        if self.animations.len() > MAX_ANIMATIONS {
            found.push(Diagnostic::new(
                "too_many_animations",
                format!("{path}.animations"),
                format!("{} animations, the limit is {MAX_ANIMATIONS}", self.animations.len()),
                "Split the sheet in several.",
            ));
            return;
        }
        let blocks = self.used_blocks();
        let of_blocks =
            blocks.iter().map(|(_, has_corners)| 9_usize.saturating_add(usize::from(*has_corners)));
        let used = of_blocks.fold(self.used_cells().len(), usize::saturating_add);
        if self.smooth && used > MAX_SMOOTH_CELLS {
            found.push(Diagnostic::new(
                "too_many_smooth_cells",
                format!("{path}.animations"),
                format!(
                    "they show {used} different cells, the limit of `smooth` is {MAX_SMOOTH_CELLS}"
                ),
                "Split the sheet in several.",
            ));
        }
        for (name, animation) in &self.animations {
            let path = format!("{path}.animations");
            check_name(&path, name, found);
            animation.validate(&format!("{path}.{name}"), found);
            let joins = animation.borders.iter().flat_map(|borders| &borders.joins);
            for unknown in joins.filter(|it| !self.animations.contains_key(*it)) {
                found.push(Diagnostic::new(
                    "unknown_animation",
                    format!("{path}.{name}.borders.joins"),
                    format!("the sheet has no animation `{unknown}`"),
                    "Use a name from `animations` of the same sheet.",
                ));
            }
        }
    }
}

impl Animation {
    /// The cell shown `ticks` after the animation started.
    pub fn cell_after(&self, ticks: u64) -> Option<u32> {
        let step = ticks.checked_div(self.ticks.into())?;
        let count = self.cells.len() as u64;
        let step =
            if self.once { step.min(count.checked_sub(1)?) } else { step.checked_rem(count)? };
        self.cells.get(usize::try_from(step).ok()?).copied()
    }

    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        if !(1..=MAX_STEPS).contains(&self.cells.len()) {
            found.push(Diagnostic::new(
                "bad_animation",
                format!("{path}.cells"),
                format!("{} cells, outside 1 to {MAX_STEPS}", self.cells.len()),
                "List the numbers of the cells, such as [0, 1, 2, 1].",
            ));
        }
        if !(1..=MAX_TICKS_PER_CELL).contains(&self.ticks) {
            found.push(Diagnostic::new(
                "bad_animation",
                format!("{path}.ticks"),
                format!("{} is outside 1 to {MAX_TICKS_PER_CELL}", self.ticks),
                "Use the ticks each cell stays; 12 is a tenth of a second at 120 ticks per second.",
            ));
        }
    }
}

impl Sprite {
    /// Starts `animation` at `tick`, unless it is already the current one. Rules may call it in
    /// every tick.
    pub fn play(&mut self, animation: &str, tick: u64) {
        if self.animation != animation {
            self.animation = animation.to_string();
            self.start = tick;
        }
    }
}

impl TileMap {
    /// How many columns and rows it has.
    pub fn size(&self) -> (usize, usize) {
        (self.rows.first().map_or(0, |row| row.chars().count()), self.rows.len())
    }

    /// The width, height and depth of each tile when the whole map has `size`.
    pub fn tile_size(&self, [width, height, depth]: [f32; 3]) -> [f32; 3] {
        let (columns, rows) = self.size();
        [width / columns as f32, height / rows as f32, depth]
    }

    /// The character of a tile, with its column and row from the top left; nothing outside the map.
    pub fn tile(&self, column: usize, row: usize) -> Option<char> {
        self.rows.get(row)?.chars().nth(column)
    }

    /// The animation that a character means; nothing for an empty tile.
    pub fn animation(&self, tile: char) -> Option<&str> {
        self.legend.get(&*tile.encode_utf8(&mut [0; 4])).map(String::as_str)
    }

    /// Whether a tile may have this character.
    pub fn knows(&self, tile: char) -> bool {
        EMPTY.contains(&tile) || self.animation(tile).is_some()
    }

    /// The animation of every tile that is not empty, with its column and row from the top left.
    pub fn tiles(&self) -> impl Iterator<Item = (usize, usize, &str)> {
        self.rows.iter().enumerate().flat_map(move |(row, text)| {
            text.chars().enumerate().filter_map(move |(column, character)| {
                Some((column, row, self.animation(character)?))
            })
        })
    }

    fn validate(&self, path: &str, sheets: &BTreeMap<String, Sheet>, found: &mut Vec<Diagnostic>) {
        for (character, animation) in &self.legend {
            let at = format!("{path}.legend");
            let mut characters = character.chars();
            let only = characters.next().filter(|_| characters.next().is_none());
            if only.is_none_or(|it| EMPTY.contains(&it) || it.is_control()) {
                found.push(Diagnostic::new(
                    "bad_legend",
                    &at,
                    format!("`{character}` is not one character, or is always empty"),
                    "Use one character that is not a space or `.`, such as `#`.",
                ));
            }
            check_animation(&at, sheets, &self.sheet, animation, found);
        }
        if let Some(unknown) = self.platforms.chars().find(|it| self.animation(*it).is_none()) {
            found.push(Diagnostic::new(
                "unknown_tile",
                format!("{path}.platforms"),
                format!("`legend` has no `{unknown}`"),
                "Write only characters of `legend`, one after another, such as `=`.",
            ));
        }
        check_sheet(path, sheets, &self.sheet, found);
        self.check_rows(path, found);
    }

    fn check_rows(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let (columns, rows) = self.size();
        if !(1..=MAX_MAP_SIDE).contains(&columns) || !(1..=MAX_MAP_SIDE).contains(&rows) {
            found.push(Diagnostic::new(
                "bad_map_size",
                format!("{path}.rows"),
                format!(
                    "{columns} x {rows} tiles, outside 1 x 1 to {MAX_MAP_SIDE} x {MAX_MAP_SIDE}"
                ),
                "Split the map in several.",
            ));
            return;
        }
        for (index, row) in self.rows.iter().enumerate() {
            let at = format!("{path}.rows[{index}]");
            let length = row.chars().count();
            if length != columns {
                found.push(Diagnostic::new(
                    "uneven_rows",
                    &at,
                    format!("{length} tiles, but the first row has {columns}"),
                    "Give every row the same length; `.` is an empty tile.",
                ));
            }
            if let Some(unknown) = row.chars().find(|it| !self.knows(*it)) {
                found.push(Diagnostic::new(
                    "unknown_tile",
                    at,
                    format!("`legend` has no `{unknown}`"),
                    "Add it to `legend` with its animation, or use `.` for an empty tile.",
                ));
            }
        }
    }
}

impl Scene {
    /// Checks the small picture, the sheets and the maps.
    pub(crate) fn check_sprites(&self, found: &mut Vec<Diagnostic>) {
        if let Some(pixels) = &self.pixels {
            pixels.validate(found);
        }
        for (name, count, limit) in
            [("sheets", self.sheets.len(), MAX_SHEETS), ("maps", self.maps.len(), MAX_MAPS)]
        {
            if count > limit {
                found.push(Diagnostic::new(
                    "too_many_sheets_or_maps",
                    name,
                    format!("{count} {name}, the limit is {limit}"),
                    "Keep only the ones this level uses.",
                ));
                return;
            }
        }
        for (name, sheet) in &self.sheets {
            check_name("sheets", name, found);
            sheet.validate(&format!("sheets.{name}"), found);
        }
        for (name, map) in &self.maps {
            check_name("maps", name, found);
            map.validate(&format!("maps.{name}"), &self.sheets, found);
        }
        for (index, entity) in self.entities.iter().enumerate() {
            let path = format!("entities[{index}]");
            let looks = [entity.model.is_some(), entity.sprite.is_some(), entity.map.is_some()];
            if looks.iter().filter(|is_there| **is_there).count() > 1 {
                found.push(Diagnostic::new(
                    "several_looks",
                    &path,
                    "it has more than one of `model`, `sprite` and `map`",
                    "Keep one, or use one entity for each.",
                ));
            }
            if let Some(sprite) = &entity.sprite {
                let path = format!("{path}.sprite");
                check_sheet(&path, &self.sheets, &sprite.sheet, found);
                let at = format!("{path}.animation");
                check_animation(&at, &self.sheets, &sprite.sheet, &sprite.animation, found);
            }
            if let Some(map) = entity.map.as_ref().filter(|it| !self.maps.contains_key(*it)) {
                found.push(Diagnostic::new(
                    "unknown_map",
                    format!("{path}.map"),
                    format!("`maps` has no `{map}`"),
                    "Add it to `maps`, or use a name from there.",
                ));
            }
        }
    }
}

pub(crate) fn check_sheet(
    path: &str,
    sheets: &BTreeMap<String, Sheet>,
    name: &str,
    found: &mut Vec<Diagnostic>,
) {
    if !sheets.contains_key(name) {
        found.push(Diagnostic::new(
            "unknown_sheet",
            format!("{path}.sheet"),
            format!("`sheets` has no `{name}`"),
            "Add it to `sheets` with its image, or use a name from there.",
        ));
    }
}

/// Checks an animation of a sheet that exists.
pub(crate) fn check_animation(
    path: &str,
    sheets: &BTreeMap<String, Sheet>,
    sheet: &str,
    animation: &str,
    found: &mut Vec<Diagnostic>,
) {
    if sheets.get(sheet).is_some_and(|it| !it.animations.contains_key(animation)) {
        found.push(Diagnostic::new(
            "unknown_animation",
            path,
            format!("the sheet `{sheet}` has no animation `{animation}`"),
            "Add it to `animations` of the sheet, or use a name from there.",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn animation(once: bool) -> Animation {
        Animation { cells: vec![4, 7, 5], ticks: 10, once, borders: None }
    }

    #[test]
    fn an_animation_starts_again_or_stops_at_its_last_cell() {
        let cells = |once, ticks: [u64; 6]| ticks.map(|it| animation(once).cell_after(it).unwrap());
        let ticks = [0, 9, 10, 29, 30, u64::MAX];
        assert_eq!(cells(false, ticks)[..5], [4, 4, 7, 5, 4]);
        assert_eq!(cells(true, ticks), [4, 4, 7, 5, 5, 5]);
    }

    #[test]
    fn playing_the_same_animation_again_does_not_start_it_again() {
        let mut sprite = Sprite {
            sheet: "hero".to_string(),
            animation: "walk".to_string(),
            start: 3,
            flipped: false,
        };
        sprite.play("walk", 8);
        assert_eq!(sprite.start, 3);
        sprite.play("jump", 9);
        assert_eq!((sprite.animation.as_str(), sprite.start), ("jump", 9));
    }

    #[test]
    fn a_map_says_where_each_tile_is() {
        let map = TileMap {
            sheet: "rock".to_string(),
            legend: [("ñ".to_string(), "wall".to_string())].into(),
            rows: vec![".ñ".to_string(), "ñ ".to_string()],
            platforms: String::new(),
        };
        assert_eq!(map.size(), (2, 2));
        assert_eq!(map.tiles().collect::<Vec<_>>(), [(1, 0, "wall"), (0, 1, "wall")]);
    }

    #[test]
    fn reads_the_colours_of_a_palette() {
        let palette = ["#1a2B3c", "1a2b3c", "#+12345", "#12", "#12345é"].map(str::to_string);
        let pixels = Pixels { width: 16, height: 16, palette: palette.into() };
        assert_eq!(pixels.colors(), [[0x1a, 0x2b, 0x3c]]);
    }
}
