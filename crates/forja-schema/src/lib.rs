//! Text formats of the engine: scenes, input logs, control bindings, sounds, promises and the
//! diagnostics that explain a mistake.

#![forbid(unsafe_code)]

mod air;
mod bindings;
mod breaks;
mod cloth;
mod diagnostic;
mod dug;
mod effects;
mod forces;
mod hair;
mod input;
mod lamp;
mod lands;
mod levels;
mod loose;
mod material;
mod menu;
mod movement;
mod music_track;
mod paint;
mod parse;
mod physics;
mod pools;
mod promises;
mod puppets;
mod regions;
mod scene;
mod screen;
mod shape;
mod sky;
mod slow;
mod smoke;
mod soft;
mod sound_loop;
mod sounds;
mod sprites;
mod sun;
mod text;
mod tiles;
mod touch;
mod unique;
mod values;
mod water;

pub use air::{AutoExposure, Colors, Focus, Fog, Look, Rain};
pub use bindings::{AxisBinding, Bindings, MAX_CONTROLS, unknown_control};
pub use breaks::{
    Breaks, MAX_HIT_SPEED, MAX_PIECE_SECONDS, MAX_PIECES, MAX_SCENE_PIECES, MIN_HIT_SPEED,
};
pub use cloth::{Cloth, Held};
pub use diagnostic::{Diagnostic, MAX_DIAGNOSTICS, limit};
pub use dug::{Dig, DugTile, GroundEdge, GroundLine, POINTS, SURFACE};
pub use effects::{Effect, EffectImage, Emitter, MAX_PARTICLES, Matter};
pub use forces::Forces;
pub use hair::{HAIR_LOCKS, Hair, HairGuide, even_directions, roots_of};
pub use input::{
    Controls, InputFrame, InputLog, InputReader, InputSpan, MAX_AXIS, MAX_ENTITY_TICKS, MAX_SPANS,
    MAX_TICKS, PHYSICS_WORK, SOFT_WORK,
};
pub use lamp::Lamp;
pub use lands::{Copies, Heights, Land};
pub use levels::MAX_LEVELS;
pub use loose::MAX_LOOSE_TILES;
pub use material::{Coat, ImageContent, Material, MaterialCorners, MaterialImage, MaterialNumber};
pub use menu::{Menu, MenuEntry};
pub use movement::{AnimationMoment, MAX_SPEED, ModelAnimation, ReplacedAnimation};
pub use music_track::MusicTrack;
pub use paint::{Blend, MAX_LAYER, Paint};
pub use parse::{
    MAX_FILE_BYTES, parse_bindings, parse_input_log, parse_promises, parse_region, parse_save,
    parse_scene, parse_sounds,
};
pub use physics::{
    Character, EntityPhysics, MAX_DENSITY, MAX_DYNAMIC_SIZE, MAX_FRICTION, MAX_GRAVITY,
    MAX_OVERLAPS, MAX_SLOPE, MAX_SOLID_SIZE, MAX_STEP, MIN_DENSITY, MIN_SOLID_SIZE, Motion,
    ScenePhysics, Space,
};
pub use pools::{Fill, MAX_POOL_CELLS, MAX_SUBSTANCES, Pool, Substance};
pub use promises::{Changes, MAX_PROMISES, Promise, Promises};
pub use puppets::{
    Actor, MAX_PART_BONES, MAX_PARTS, MAX_POSES, MAX_PUPPET_BONES, MAX_PUPPETS, Part, Pose, Puppet,
    PuppetAnimation, PuppetBone, Way,
};
pub use regions::{Cell, Grid, Region, RegionPlane, Regions};
pub use scene::{
    Camera, Entity, FAR_METRES, MAX_COORDINATE, MAX_DEGREES, MAX_ENTITIES, MAX_MODELS,
    MAX_NAME_LENGTH, MAX_TAGS, NEAR_METRES, Projection, Scene,
};
pub use screen::Screen;
pub use shape::Shape;
pub use sky::Sky;
pub use slow::SlowThing;
pub use smoke::Smoke;
pub use soft::{MAX_SOFT, Wind, Worn};
pub use sound_loop::SoundLoop;
pub use sounds::{
    Fade, LoopCue, LoopLayer, MAX_CUES, MAX_LAYERS, MAX_TRACKS, MAX_VARIANTS, MAX_VOLUME_DB, Music,
    RoomEcho, SILENCE_DB, SOUND_FIX, SOUND_RATE, SoundCue, Sounds, USUAL_MUSIC, Walls,
};
pub use sprites::{
    Animation, MAX_ANIMATIONS, MAX_CELL_SIDE, MAX_COLORS, MAX_MAP_SIDE, MAX_MAPS, MAX_PICTURE_SIDE,
    MAX_SHEETS, MAX_SMOOTH_CELLS, MAX_STEPS, MIN_PICTURE_SIDE, Pixels, Rim, Sheet, Sprite, TileMap,
};
pub use sun::Sun;
pub use text::{Label, LabelPlace, Text, TextPlace};
pub use tiles::{ChangedTile, TileChanges};
pub use touch::{
    Corner, MAX_TOUCH_AREAS, MIN_TOUCH_RADIUS, TouchArea, TouchKind, TouchLabel, TouchMark,
};
pub use unique::unique_names;
pub use values::{MAX_VALUE_NUMBER, MAX_VALUE_TEXT, MAX_VALUES, Value};
pub use water::Water;

/// Version of the files this engine reads, except scenes and saved games.
pub const FORMAT_VERSION: u32 = 1;
/// The one of scenes and of saved games, which keep what a scene has.
pub const SCENE_FORMAT: u32 = 2;
