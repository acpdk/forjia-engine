//! Text formats of the engine: scenes, input logs, control bindings, sounds and the diagnostics
//! that explain a mistake.

#![forbid(unsafe_code)]

mod air;
mod bindings;
mod diagnostic;
mod effects;
mod forces;
mod input;
mod lamp;
mod levels;
mod menu;
mod movement;
mod parse;
mod physics;
mod regions;
mod scene;
mod shape;
mod sky;
mod smoke;
mod sound_loop;
mod sounds;
mod sprites;
mod sun;
mod text;
mod touch;
mod unique;
mod values;

pub use air::{Fog, Look};
pub use bindings::{AxisBinding, Bindings, MAX_CONTROLS, unknown_control};
pub use diagnostic::{Diagnostic, MAX_DIAGNOSTICS, limit};
pub use effects::{Effect, Emitter, MAX_PARTICLES};
pub use forces::Forces;
pub use input::{
    Controls, InputFrame, InputLog, InputSpan, MAX_AXIS, MAX_ENTITY_TICKS, MAX_SPANS, MAX_TICKS,
    PHYSICS_WORK,
};
pub use lamp::Lamp;
pub use levels::MAX_LEVELS;
pub use menu::{Menu, MenuEntry};
pub use movement::{AnimationMoment, MAX_SPEED, ModelAnimation, ReplacedAnimation};
pub use parse::{
    MAX_FILE_BYTES, parse_bindings, parse_input_log, parse_region, parse_save, parse_scene,
    parse_sounds,
};
pub use physics::{
    EntityPhysics, MAX_DENSITY, MAX_DYNAMIC_SIZE, MAX_FRICTION, MAX_GRAVITY, MAX_OVERLAPS,
    MAX_SOLID_SIZE, MIN_DENSITY, MIN_SOLID_SIZE, Motion, ScenePhysics, Space,
};
pub use regions::{Cell, Grid, Region, RegionPlane, Regions};
pub use scene::{
    Camera, Entity, FAR_METRES, MAX_COORDINATE, MAX_DEGREES, MAX_ENTITIES, MAX_MODELS,
    MAX_NAME_LENGTH, MAX_TAGS, NEAR_METRES, Projection, Scene,
};
pub use shape::Shape;
pub use sky::Sky;
pub use smoke::Smoke;
pub use sound_loop::SoundLoop;
pub use sounds::{
    Fade, LoopCue, LoopLayer, MAX_CUES, MAX_LAYERS, MAX_VARIANTS, MAX_VOLUME_DB, Music, SILENCE_DB,
    SOUND_FIX, SOUND_RATE, SoundCue, Sounds,
};
pub use sprites::{
    Animation, MAX_ANIMATIONS, MAX_CELL_SIDE, MAX_COLORS, MAX_MAP_SIDE, MAX_MAPS, MAX_PICTURE_SIDE,
    MAX_SHEETS, MAX_STEPS, MIN_PICTURE_SIDE, Pixels, Sheet, Sprite, TileMap,
};
pub use sun::Sun;
pub use text::{Label, LabelPlace, Text, TextPlace};
pub use touch::{
    Corner, MAX_TOUCH_AREAS, MIN_TOUCH_RADIUS, TouchArea, TouchKind, TouchLabel, TouchMark,
};
pub use unique::unique_names;
pub use values::{MAX_VALUE_NUMBER, MAX_VALUE_TEXT, MAX_VALUES, Value};

/// Version of the scene and input log formats this engine reads.
pub const FORMAT_VERSION: u32 = 1;
