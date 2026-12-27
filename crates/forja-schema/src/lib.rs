//! Text formats of the engine: scenes, input logs and the diagnostics that explain a mistake.

mod diagnostic;
mod input;
mod parse;
mod scene;

pub use diagnostic::Diagnostic;
pub use input::{InputLog, InputSpan, MAX_SPANS, MAX_TICKS};
pub use parse::{MAX_FILE_BYTES, parse_input_log, parse_scene};
pub use scene::{Camera, Entity, MAX_ENTITIES, MAX_ID_LENGTH, Projection, Scene};

/// Version of the scene and input log formats this engine reads.
pub const FORMAT_VERSION: u32 = 1;
