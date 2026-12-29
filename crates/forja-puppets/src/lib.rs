//! Drawn characters with bones: where each bone of a puppet is at a moment, and where that takes
//! the corners of its drawings.
//!
//! The simulation and the picture use the same sums, so that a sword hits where it is seen.

#![forbid(unsafe_code)]

mod curve;
mod mesh;
mod skeleton;
mod stand;

pub use mesh::{Corner, Mesh};
pub use skeleton::{Bones, Skeleton};
pub use stand::Stand;
