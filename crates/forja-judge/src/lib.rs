//! The right light of a frame, computed slowly by following paths of light at random, in the
//! processor alone. It needs no graphics card and shares no code with `forja-render`, so that a mistake
//! of one is not hidden by the same mistake in the other. Games never use it: it says how far the fast
//! picture is from the right one, and where.
//!
//! What is right here is how light travels. The lamps, the sun, the sky and the surfaces are the ones that
//! the engine defines: `light.wgsl` and `model.wgsl` say how much a surface sends back.
#![forbid(unsafe_code)]
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "no game runs this crate, and checks in each step of a ray would double its time"
)]
#![allow(
    clippy::disallowed_methods,
    reason = "nothing here changes a game, so the last bit may differ between systems"
)]

mod air;
mod bent;
mod chance;
mod compare;
mod compile;
mod cubes;
mod file;
mod fit;
mod geometry;
mod land;
mod machine;
mod motion;
mod paths;
mod prepare;
mod sight;
mod skins;
mod sources;
mod surface;
mod tree;
mod zones;

pub use compare::{Difference, Seen, Tile, compare, engine_light, shown};
pub use motion::{Fault, FaultKind, Moment, Motion, motion};
pub use paths::{Judge, Point, Reference, ray_of};
pub use sources::Source;
pub use surface::environment;
pub use zones::Zones;
