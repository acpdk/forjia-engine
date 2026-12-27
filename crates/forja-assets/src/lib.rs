//! Reads 3D models and their textures from GLB files, the binary form of glTF, and images from PNG
//! files.
//!
//! The result is plain data that any renderer can use: every part already in its place, one mesh
//! for each material. Files come from anywhere, so every size is limited and a mistake is an
//! [`AssetError`], never a panic.
#![forbid(unsafe_code)]

mod accessor;
mod error;
mod geometry;
mod material;
mod model;
mod source;
mod texture;

pub use error::AssetError;
pub use model::{
    Alpha, MAX_TEXTURE_SIDE, MAX_TRIANGLES, MAX_VERTICES, Material, Mesh, Model, Texture,
    TextureUse, Vertex, Wrap,
};
