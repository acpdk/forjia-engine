use std::collections::BTreeMap;

use forja_assets::{Model, Texture};
use forja_schema::{Effect, Pixels, Sheet, TileMap};

/// Everything a level needs to be drawn, by the names that its frames use.
#[derive(Clone, Debug, Default)]
pub struct Art {
    /// The 3D models.
    pub models: BTreeMap<String, Model>,
    /// The images of sprites and tiles.
    pub sheets: BTreeMap<String, SheetArt>,
    /// The tile maps.
    pub maps: BTreeMap<String, TileMap>,
    /// The particles.
    pub effects: BTreeMap<String, Effect>,
    /// The small picture of a pixel art level.
    pub pixels: Option<Pixels>,
}

/// A sheet with its images.
#[derive(Clone, Debug)]
pub struct SheetArt {
    /// Its cells and animations.
    pub sheet: Sheet,
    /// Its colours.
    pub image: Texture,
    /// The direction each pixel looks at, with the size of `image`.
    pub relief: Option<Texture>,
}
