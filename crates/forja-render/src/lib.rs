//! Draws a frame without a window. No other crate names wgpu, so that updating it stays here.

mod frame;
mod gpu;

pub use frame::{Box3, Frame, Image};
pub use gpu::{MAX_IMAGE_SIDE, RenderError, Renderer};
