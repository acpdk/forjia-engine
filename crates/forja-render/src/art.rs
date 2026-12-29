use std::collections::BTreeMap;

use forja_assets::{Font, Model, Texture};
use forja_schema::{Effect, Look, Pixels, Sheet, TileMap};

/// Everything a level needs to be drawn, by the names that its frames use.
#[derive(Clone, Debug, Default)]
pub struct Art {
    /// The 3D models.
    pub models: BTreeMap<String, Model>,
    /// Whether things may break into pieces, to be ready before the first one does.
    pub breaks: bool,
    /// The images of sprites and tiles.
    pub sheets: BTreeMap<String, SheetArt>,
    /// The tile maps.
    pub maps: BTreeMap<String, TileMap>,
    /// The particles.
    pub effects: BTreeMap<String, Effect>,
    /// The fonts of the texts.
    pub fonts: BTreeMap<String, Font>,
    /// The small picture of a pixel art level.
    pub pixels: Option<Pixels>,
    /// The looks that its frames may have. The first frame prepares all of them, and models send
    /// light back only if one has `bounced_light`.
    pub looks: Vec<Look>,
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
