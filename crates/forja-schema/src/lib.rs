//! Text formats of the engine: scenes, input logs, control bindings and the diagnostics
//! that explain a mistake.

#![forbid(unsafe_code)]

mod bindings;
mod diagnostic;
mod forces;
mod input;
mod parse;
mod physics;
mod scene;
mod shape;
mod unique;

pub use bindings::{AxisBinding, Bindings, MAX_CONTROLS, unknown_control};
pub use diagnostic::{Diagnostic, MAX_DIAGNOSTICS, limit};
pub use forces::Forces;
pub use input::{
    Controls, InputFrame, InputLog, InputSpan, MAX_AXIS, MAX_ENTITY_TICKS, MAX_SPANS, MAX_TICKS,
    PHYSICS_WORK,
};
pub use parse::{MAX_FILE_BYTES, parse_bindings, parse_input_log, parse_scene};
pub use physics::{
    EntityPhysics, MAX_DENSITY, MAX_DYNAMIC_SIZE, MAX_FRICTION, MAX_GRAVITY, MAX_OVERLAPS,
    MAX_SOLID_SIZE, MIN_DENSITY, MIN_SOLID_SIZE, Motion, ScenePhysics, Space,
};
pub use scene::{
    Camera, Entity, FAR_METRES, MAX_COORDINATE, MAX_DEGREES, MAX_ENTITIES, MAX_NAME_LENGTH,
    MAX_TAGS, NEAR_METRES, Projection, Scene,
};
pub use shape::Shape;

/// Version of the scene and input log formats this engine reads.
pub const FORMAT_VERSION: u32 = 1;
