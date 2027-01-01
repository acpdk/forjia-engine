//! Draws a frame in a window or without one. No other crate names wgpu, so that updating it stays
//! here.

#![forbid(unsafe_code)]

mod adapt;
mod arrived;
mod art;
#[cfg(test)]
#[path = "../tests/ball/mod.rs"]
mod ball_for_tests;
pub mod bends;
mod bodies;
mod broken;
mod budget;
mod cloths;
mod clusters;
mod coarse;
mod coat_images;
mod coats;
mod contact;
mod coverage;
mod cull;
mod detail;
mod device;
mod error;
mod eye;
mod fills;
mod finish;
#[allow(warnings, clippy::all)]
mod first_time;
mod flames;
mod flat_bounces;
mod flat_shadows;
mod frame;
mod grid;
mod grids;
mod groups;
mod hairs;
mod images;
mod items;
mod kept;
mod labels;
mod lamp_shadows;
mod lamps;
mod land;
mod layers;
mod letters;
#[allow(warnings, clippy::all)]
mod log_made;
#[cfg(test)]
#[path = "../../forja-assets/tests/letters/mod.rs"]
mod letters_for_tests;
mod many;
mod marks;
mod material;
mod mipmaps;
mod mirrors;
mod mistakes;
mod models;
mod order;
mod outlines;
mod painter;
mod paints;
mod palette;
mod particles;
mod past;
#[cfg(not(target_arch = "wasm32"))]
mod picture;
mod pools;
mod prepared;
mod puppets;
mod pyramid;
mod quality;
mod rain;
mod reflections;
#[cfg(not(target_arch = "wasm32"))]
mod rehearsal;
mod ripples;
mod rounds;
mod screen;
mod settle;
mod shade;
mod shadows;
mod sight;
mod sky;
mod slots;
mod small_world;
mod smoke;
mod spread;
mod sprite_drawers;
mod sprite_sheets;
mod sprites;
mod squeeze;
#[cfg_attr(
    target_arch = "wasm32",
    expect(dead_code, reason = "a browser does not say these times")
)]
mod stages;
mod steady;
mod still;
mod summed;
mod texts;
mod things;
mod through;
mod tile_maps;
#[cfg(not(target_arch = "wasm32"))]
mod turns;
mod view;
mod volume;
mod water;
mod window;
mod world;

/// Reads the materials of the game, for who follows their light without a graphics card.
#[cfg(not(target_arch = "wasm32"))]
pub use wgpu::naga;

pub use art::{Art, Shapes, SheetArt};
pub use broken::triangles_of_piece;
pub use cloths::{ClothCorner, triangles_of_cloth};
pub use coats::{ImageArt, MaterialArt, MaterialMistake};
pub use error::{MAX_IMAGE_SIDE, RenderError};
pub use eye::used_to_light_of;
pub use first_time::Shows;
pub use frame::{
    Frame, Image, Item, MAX_PICTURE_HOLES, OnBone, PastPlace, PlacedCloth, PlacedCoat,
    PlacedEffect, PlacedGrid, PlacedGroup, PlacedHair, PlacedHole, PlacedLabel, PlacedLamp,
    PlacedMap, PlacedModel, PlacedPiece, PlacedPool, PlacedPuppet, PlacedRipple, PlacedSmoke,
    PlacedSprite, PlacedWater, eye_of,
};
#[cfg(not(target_arch = "wasm32"))]
pub use picture::Renderer;
pub use prepared::{
    MOST_LEVELS, PreparedKind, PreparedLight, PreparedSource, PreparedThing, pack_light,
    unpack_light,
};
pub use quality::{LEAST_RESOLUTION, Quality};
#[cfg(not(target_arch = "wasm32"))]
pub use rehearsal::{SeenDistances, ShadowEnds};
pub use spread::MOST_SPREAD;
pub use window::WindowRenderer;
