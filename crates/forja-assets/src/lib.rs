//! Reads 3D models and their textures from GLB files, the binary form of glTF, and images from PNG
//! files.
//!
//! The result is plain data that any renderer can use: one mesh for each material, with
//! its parts in their place or with the bones that move them. Files come from anywhere, so every size is limited and a mistake is an
//! [`AssetError`], never a panic.
#![forbid(unsafe_code)]

mod accessor;
mod curve;
mod detail;
mod error;
mod field;
mod font;
mod geometry;
#[cfg(not(target_arch = "wasm32"))]
mod kept;
mod land;
mod layers;
mod material;
mod model;
mod patches;
mod rig;
mod shapes;
mod source;
mod texture;
mod tree;
mod volume;
mod widen;

pub use error::AssetError;
pub use field::{Field, FieldCell};
pub use font::{Font, LETTER_SIDE, Letter, LetterPicture};
pub use forja_work::{in_parallel, in_the_background};
#[cfg(not(target_arch = "wasm32"))]
pub use kept::Found;
pub use land::load_heights;
pub use model::{
    Alpha, Content, HeldTextures, MAX_TEXTURE_SIDE, MAX_TRIANGLES, MAX_VERTICES, Material, Mesh,
    Model, SharedTextures, Texture, TextureUse, Vertex, Wrap,
};
pub use patches::{Patch, Patches, Step};
pub use rig::{Layer, MAX_BONES, Rig, corner_move};
pub use shapes::Shift;
pub use source::{read as read_file, read_text};
pub use volume::volume_of;
