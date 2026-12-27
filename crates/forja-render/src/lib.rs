//! Draws a frame in a window or without one. No other crate names wgpu, so that updating it stays
//! here.

#![forbid(unsafe_code)]

mod error;
mod frame;
mod material;
mod mipmaps;
mod models;
mod painter;
mod picture;
mod window;

pub use error::RenderError;
pub use frame::{Box3, Frame, Image, PlacedModel};
pub use picture::{MAX_IMAGE_SIDE, Renderer};
pub use window::WindowRenderer;
