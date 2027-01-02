use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::effects::MAX_EFFECTS;
use crate::levels::MAX_LEVELS;
use crate::material::MAX_MATERIALS;
use crate::menu::MAX_MENUS;
use crate::puppets::MAX_PUPPETS;
use crate::shape::only_a_name;
use crate::sprites::{MAX_MAPS, MAX_SHEETS};
use crate::text::{MAX_FONTS, MAX_TEXTS};
use crate::unique::unique_names;
use crate::values::{MAX_VALUES, check_values};
use crate::{
    Actor, Breaks, Cloth, Coat, Diagnostic, Effect, Emitter, EntityPhysics, Fog, Hair, Label, Lamp,
    Look, Material, Menu, ModelAnimation, Paint, Pixels, Puppet, ScenePhysics, Screen, Shape,
    Sheet, Sky, SlowThing, Smoke, Sprite, Sun, Text, TileMap, Value, Water, Wind, Worn,
};

/// Most entities a scene may hold.
pub const MAX_ENTITIES: usize = 10_000;
/// Longest entity id or tag, in bytes.
pub const MAX_NAME_LENGTH: usize = 64;
/// Most models of one scene.
pub const MAX_MODELS: usize = 256;
/// Most shapes that an entity may name in its expression.
pub const MAX_EXPRESSION: usize = 256;
/// Most tags of one entity.
pub const MAX_TAGS: usize = 16;
/// Largest coordinate and size, in metres; beyond it 32-bit floats lose the centimetres.
pub const MAX_COORDINATE: f32 = 100_000.0;
/// Furthest an entity may start turned around each axis, in degrees.
pub const MAX_DEGREES: f32 = 360.0;
/// Nothing closer to the camera is drawn.
pub const NEAR_METRES: f32 = 0.1;
/// Nothing further from the camera is drawn.
pub const FAR_METRES: f32 = 1_000.0;
/// Smallest visible height of an orthographic camera, in metres.
const MIN_VIEW_HEIGHT: f32 = 0.01;
/// Each one is drawn once when the level starts.
const MAX_OTHER_LOOKS: usize = 8;
/// How far from vertical a camera must look, as a share of its distance to the target.
const MIN_TILT: f32 = 0.001;

/// The start of a level. Metres, Y up, right-handed; colours are linear RGB from 0 to 1.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Format version; this engine reads 2.
    pub format: u32,
    /// Start of the random sequence; the same seed and inputs give the same game.
    pub seed: u64,
    /// Colour behind everything.
    #[schemars(inner(range(min = 0, max = 1)))]
    pub background: [f32; 3],
    /// Point of view.
    pub camera: Camera,
    /// The light. Without it, white light comes from above and there are no shadows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun: Option<Sun>,
    /// What surrounds the level, instead of `background`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sky: Option<Sky>,
    /// Air that hides what is far. Without it everything is clear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fog: Option<Fog>,
    /// Air that moves cloth and hair. Without it the air is still.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wind: Option<Wind>,
    /// How bright the picture is and how light spreads in it. Without it, light is shown as it is
    /// and what is brighter than white is cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// Other looks that the rules may give to the level while it is played. They are prepared when it
    /// starts, so that the picture does not stop for a moment when they come. Only what they turn on
    /// matters, such as `mirrors`: `exposure`, `glow` and the colours need nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schemars(length(max = MAX_OTHER_LOOKS))]
    pub other_looks: Vec<Look>,
    /// What the rules may make appear while the level is played and no entity has when it starts, such as
    /// `["water", "lamps"]`. It is prepared while the level loads, so that the picture does not stop for
    /// a moment when it comes. What the scene shows from the start is prepared without saying it here.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub may_show: BTreeSet<SlowThing>,
    /// The 3D models of the level: a name for each `.glb` file. Paths are relative to the
    /// scene and use `/`. The `check` command shows the proportions of each model.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_MODELS))]
    pub models: BTreeMap<String, String>,
    /// How surfaces look when the game writes it itself, by name. An entity takes one with `material`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_MATERIALS))]
    pub materials: BTreeMap<String, Material>,
    /// Makes the whole level pixel art: it is drawn in a small picture, and each of its pixels is
    /// then shown as a square of whole pixels, with black bars around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixels: Option<Pixels>,
    /// How narrow and how wide the picture may be, with black bars in the screens that are more. The
    /// height that the camera sees does not change. Without it every screen is filled, and a wider
    /// one shows more of the level at the sides. Not with `pixels`, which already has one shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen: Option<Screen>,
    /// The images of the sprites and tiles, by name.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_SHEETS))]
    pub sheets: BTreeMap<String, Sheet>,
    /// The tile maps, by name. An entity draws one with `map`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_MAPS))]
    pub maps: BTreeMap<String, TileMap>,
    /// The grounds made of heights, by name. An entity shows one with `land`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub lands: BTreeMap<String, crate::Land>,
    /// The places of many copies of a model, by name. An entity shows them with `copies`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub copies: BTreeMap<String, crate::Copies>,
    /// The drawn characters that move with bones, by name. An entity shows one with `puppet`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_PUPPETS))]
    pub puppets: BTreeMap<String, Puppet>,
    /// Particles, by name. An entity shows them with `emitter`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_EFFECTS))]
    pub effects: BTreeMap<String, Effect>,
    /// The fonts of the texts: a name for each `.ttf` or `.otf` file, with paths like those of
    /// `models`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_FONTS))]
    pub fonts: BTreeMap<String, String>,
    /// Letters over the picture, by name. The rules may change them. In the alphabetical order of
    /// their names, the last one is on top.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_TEXTS))]
    pub texts: BTreeMap<String, Text>,
    /// The menus, by name. The rules open them.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_MENUS))]
    pub menus: BTreeMap<String, Menu>,
    /// What flows or piles up in the pools, by name.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = crate::MAX_SUBSTANCES))]
    pub substances: BTreeMap<String, crate::Substance>,
    /// How the entities with `physics` collide and fall. Without it nothing does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics: Option<ScenePhysics>,
    /// The levels that the rules can go to from this one: names of `.json` scenes beside it, such as
    /// `cave` for `cave.json`.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[schemars(extend("maxItems" = MAX_LEVELS))]
    pub levels: BTreeSet<String>,
    /// The rest of a map too large to be in the game at once: only the parts near the player are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regions: Option<crate::Regions>,
    /// Everything in the level; each `id` is unique.
    #[schemars(length(max = MAX_ENTITIES))]
    pub entities: Vec<Entity>,
}

/// Point of view of a scene.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    /// Where the camera is.
    pub position: [f32; 3],
    /// The point it looks at, 0.1 to 1000 metres away and not straight above or below `position`.
    /// Nothing closer or further than that is drawn.
    pub target: [f32; 3],
    /// How depth is drawn.
    pub projection: Projection,
}

/// How depth is drawn.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Projection {
    /// Far things look smaller.
    Perspective {
        /// Vertical angle of view, between 1 and 170 degrees.
        #[schemars(range(min = 1, max = 170))]
        fov_degrees: f32,
    },
    /// Size does not change with distance; for 2D and isometric games.
    Orthographic {
        /// Height of the visible area, in metres.
        height: f32,
    },
}

/// One thing in the level, drawn with its shape or as a model.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    /// Unique name: lowercase letters, digits, `_` and `-`.
    #[schemars(regex(pattern = r"^[a-z0-9_-]{1,64}$"))]
    pub id: String,
    /// Roles the game rules look for, such as `coin`; written like an id.
    #[serde(default)]
    #[schemars(length(max = MAX_TAGS), inner(regex(pattern = r"^[a-z0-9_-]{1,64}$")))]
    pub tags: BTreeSet<String>,
    /// What the rules of the game know about it, such as `{"health": 3, "key": "gold"}`: numbers,
    /// `true` or `false`, and texts, each with a name written like an id. The rules may change them; the engine does not use them.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend(
        "maxProperties" = MAX_VALUES,
        "propertyNames" = {"pattern": "^[a-z0-9_-]{1,64}$"}
    ))]
    pub values: BTreeMap<String, Value>,
    /// Its centre.
    pub position: [f32; 3],
    /// Degrees it is turned around the x, y and z axes of the level, in that order. Seen from the
    /// positive end of the axis, a positive angle turns counter-clockwise.
    #[serde(default)]
    #[schemars(inner(range(min = -MAX_DEGREES, max = MAX_DEGREES)))]
    pub rotation: [f32; 3],
    /// What it looks like.
    #[serde(default, deserialize_with = "only_a_name")]
    pub shape: Shape,
    /// Full width, height and depth before it turns; each above 0.
    pub size: [f32; 3],
    /// Its colour. It multiplies the colours of a model: `[1, 1, 1]` leaves them as they are.
    #[schemars(inner(range(min = 0, max = 1)))]
    pub color: [f32; 3],
    /// How its shape looks, instead of a plain `color`. The material reads `color` too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Coat>,
    /// Name of the model to draw instead of the shape, from `models`. It is centred in the box of
    /// `size`, turned with it, and as large as fits without changing its proportions. One with bones
    /// or animations takes the height of `size` instead, whatever its width, which changes when it
    /// moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The animation that `model` or `puppet` plays. Without it, it is at rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<ModelAnimation>,
    /// How much of each shape of `model` is seen, from 0 to 1, whatever the animation says:
    /// `{"smile": 0.7}`. `check` lists the shapes of each model.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "unique_names"
    )]
    pub expression: BTreeMap<String, f32>,
    /// Image to draw instead of the shape. It fills the width and height of `size`, looks at +z
    /// before it turns, and `color` multiplies its colours. What is nearer to the camera hides
    /// the rest, so give a different z to things that cross, or a layer with `paint`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite: Option<Sprite>,
    /// Drawn character with bones to draw instead of the shape. It takes the height of `size`, stands
    /// at the bottom of its box and looks at +z before it turns, and `color` multiplies its colours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub puppet: Option<Actor>,
    /// Name of the tile map to draw instead of the shape, from `maps`. It fills `size` as a sprite
    /// does. With `physics` its tiles collide; draw what only decorates with another map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<String>,
    /// Name of the places, from `copies`, in which its `model` is drawn instead of here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<String>,
    /// Name of the ground to draw instead of the shape, from `lands`. It fills `size`. With `physics`
    /// things walk on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub land: Option<String>,
    /// How its sprite, map, particles or label go over what is behind: their layer, how much of them
    /// is seen and how their colours mix.
    #[serde(default, skip_serializing_if = "Paint::is_default")]
    pub paint: Paint,
    /// Whether what is opaque of its `sprite` or `map` stops the light of the lamps with
    /// `flat_shadows`, across x and y and whatever the z of each thing. Leave it out for
    /// backgrounds and for what only decorates.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub blocks_light: bool,
    /// Particles that come out of its box. Its model, sprite or map is drawn too, but not its
    /// shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emitter: Option<Emitter>,
    /// Letters on it or above it, such as a sign or a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<Label>,
    /// Light that it gives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lamp: Option<Lamp>,
    /// Water that fills its box, drawn instead of its shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub water: Option<Water>,
    /// Its box is a pool in 2D where `substances` flow, pile up and push things. Its shape is not
    /// drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<crate::Pool>,
    /// Whether its box is a room: inside, light bounces between things, and what shines reflects
    /// them and not only the sky. Its model, sprite or map is drawn too, but not its shape.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub room: bool,
    /// Smoke that comes out of it and fills the rooms around. Its model, sprite or map is drawn too,
    /// but not its shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smoke: Option<Smoke>,
    /// Cloth to draw instead of the shape, which hangs and moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloth: Option<Cloth>,
    /// Hair that grows from it. Its model, sprite or map is drawn too, but not its shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hair: Option<Hair>,
    /// Who wears its cloth or its hair, as a cape or on the head: it goes where they go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worn: Option<Worn>,
    /// How it collides. Without it, it passes through everything and only the rules move it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub physics: Option<EntityPhysics>,
    /// How it breaks into pieces, when something hits it or when the rules say so. It needs
    /// `physics`, and only a `shape` breaks: not a model, a sprite or a map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub breaks: Option<Breaks>,
}

impl Scene {
    /// Every rule the types cannot express that this scene breaks.
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_scene_format(self.format, &mut found);
        check_color("background", self.background, &mut found);
        self.camera.validate(&mut found);
        if let Some(sun) = &self.sun {
            sun.validate(&mut found);
        }
        if let Some(sky) = &self.sky {
            sky.validate(&mut found);
        }
        if let Some(fog) = &self.fog {
            fog.validate(&mut found);
        }
        if let Some(look) = &self.look {
            look.validate("look", &mut found);
        }
        if let Some(wind) = &self.wind {
            wind.validate(&mut found);
        }
        if self.other_looks.len() > MAX_OTHER_LOOKS {
            found.push(Diagnostic::new(
                "too_many_looks",
                "other_looks",
                format!("{} looks, the limit is {MAX_OTHER_LOOKS}", self.other_looks.len()),
                "Join them: one look with everything that they turn on prepares it all.",
            ));
        }
        for (index, look) in self.other_looks.iter().take(MAX_OTHER_LOOKS).enumerate() {
            look.validate(&format!("other_looks[{index}]"), &mut found);
        }
        if self.models.len() > MAX_MODELS {
            found.push(Diagnostic::new(
                "too_many_models",
                "models",
                format!("{} models, the limit is {MAX_MODELS}", self.models.len()),
                "Keep only the ones this level uses.",
            ));
            return found;
        }
        let mut files = BTreeSet::new();
        for (name, file) in &self.models {
            check_name("models", name, &mut found);
            if !files.insert(file) {
                found.push(Diagnostic::new(
                    "repeated_model",
                    format!("models.{name}"),
                    "another model has the same file",
                    "Keep one of them; many entities can use the same model.",
                ));
            }
        }
        self.check_lands(&mut found);
        self.check_copies(&mut found);
        self.check_materials(&mut found);
        self.check_sprites(&mut found);
        self.check_screen(&mut found);
        self.check_puppets(&mut found);
        self.check_effects(&mut found);
        self.check_texts(&mut found);
        self.check_menus(&mut found);
        self.check_physics(&mut found);
        self.check_pools(&mut found);
        self.check_levels(&mut found);
        self.check_entities(&mut found);
        self.check_regions(&mut found);
        found
    }

    /// Checks `entities` with what they name of the scene.
    pub(crate) fn check_entities(&self, found: &mut Vec<Diagnostic>) {
        if self.entities.len() > MAX_ENTITIES {
            found.push(Diagnostic::new(
                "too_many_entities",
                "entities",
                format!("{} entities, the limit is {MAX_ENTITIES}", self.entities.len()),
                "Remove entities, or put them in `regions`, which are only there near the player.",
            ));
            return;
        }
        let mut ids = BTreeSet::new();
        for (index, entity) in self.entities.iter().enumerate() {
            entity.validate(&format!("entities[{index}]"), found);
            if let Some(model) = entity.model.as_ref().filter(|it| !self.models.contains_key(*it)) {
                found.push(Diagnostic::new(
                    "unknown_model",
                    format!("entities[{index}].model"),
                    format!("`models` has no `{model}`"),
                    "Add it to `models` with its file, or use a name from there.",
                ));
            }
            if !ids.insert(&entity.id) {
                found.push(Diagnostic::new(
                    "duplicate_id",
                    format!("entities[{index}].id"),
                    format!("`{}` is already used by another entity", entity.id),
                    "Give each entity its own id.",
                ));
            }
        }
        self.check_lands_of_entities(found);
        self.check_copies_of_entities(found);
        self.check_coats(found);
        self.check_sprites_of_entities(found);
        self.check_actors(found);
        self.check_paint(found);
        self.check_animations(found);
        self.check_expressions(found);
        self.check_emitters(found);
        self.check_labels(found);
        self.check_physics_of_entities(found);
        self.check_smoke(found);
        self.check_breaks(found);
        self.check_soft(found);
        self.check_pools_of_entities(found);
    }
}

impl Camera {
    fn validate(&self, found: &mut Vec<Diagnostic>) {
        check_coordinates("camera.position", &self.position, found);
        check_coordinates("camera.target", &self.target, found);
        self.check_direction(found);
        match self.projection {
            Projection::Perspective { fov_degrees } if !(1.0..=170.0).contains(&fov_degrees) => {
                found.push(Diagnostic::new(
                    "bad_fov",
                    "camera.projection.fov_degrees",
                    format!("{fov_degrees} is outside 1 to 170"),
                    "Use a value from 1 to 170, such as 60.",
                ));
            }
            Projection::Orthographic { height }
                if !(MIN_VIEW_HEIGHT..=MAX_COORDINATE).contains(&height) =>
            {
                found.push(Diagnostic::new(
                    "bad_height",
                    "camera.projection.height",
                    format!("{height} is outside {MIN_VIEW_HEIGHT} to {MAX_COORDINATE}"),
                    "Use the visible height in metres, such as 10.",
                ));
            }
            _ => {}
        }
    }

    fn check_direction(&self, found: &mut Vec<Diagnostic>) {
        let [from_x, from_y, from_z] = self.position.map(f64::from);
        let [to_x, to_y, to_z] = self.target.map(f64::from);
        let (x, y, z) = (to_x - from_x, to_y - from_y, to_z - from_z);
        let horizontal = (x * x + z * z).sqrt();
        let distance = (x * x + y * y + z * z).sqrt();
        if !(f64::from(NEAR_METRES)..=f64::from(FAR_METRES)).contains(&distance) {
            found.push(Diagnostic::new(
                "bad_camera_distance",
                "camera.target",
                format!(
                    "it is {distance} metres from `position`, outside {NEAR_METRES} to {FAR_METRES}"
                ),
                "Move `target` along the same line until it is, for example, 10 metres away.",
            ));
        } else if horizontal < distance * f64::from(MIN_TILT) {
            found.push(Diagnostic::new(
                "vertical_camera",
                "camera.target",
                "the camera looks straight up or down, so `up` is undefined",
                "Move `target` or `position` in x or z by at least 0.1 % of their distance.",
            ));
        }
    }
}

impl Entity {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        check_name(&format!("{path}.id"), &self.id, found);
        if self.tags.len() > MAX_TAGS {
            found.push(Diagnostic::new(
                "too_many_tags",
                format!("{path}.tags"),
                format!("{} tags, the limit is {MAX_TAGS}", self.tags.len()),
                "Keep only the tags the rules look for.",
            ));
        } else {
            for tag in &self.tags {
                check_name(&format!("{path}.tags"), tag, found);
            }
        }
        check_values(&format!("{path}.values"), &self.values, found);
        if self.blocks_light && self.sprite.is_none() && self.map.is_none() {
            found.push(Diagnostic::new(
                "nothing_blocks_light",
                format!("{path}.blocks_light"),
                "this entity has no `sprite` and no `map`, and only they block light like this",
                "Remove it: a shape or a model already stops the light of a lamp with `shadows`.",
            ));
        }
        check_coordinates(&format!("{path}.position"), &self.position, found);
        check_color(&format!("{path}.color"), self.color, found);
        if let Some(lamp) = &self.lamp {
            lamp.validate(&format!("{path}.lamp"), found);
        }
        if let Some(water) = &self.water {
            water.validate(&format!("{path}.water"), found);
        }
        if !self.rotation.iter().all(|degrees| degrees.abs() <= MAX_DEGREES) {
            found.push(Diagnostic::new(
                "bad_rotation",
                format!("{path}.rotation"),
                format!("every angle must be between -{MAX_DEGREES} and {MAX_DEGREES} degrees"),
                "Use degrees around x, y and z, such as [0, 90, 0].",
            ));
        }
        if !self.size.iter().all(|side| *side > 0.0 && *side <= MAX_COORDINATE) {
            found.push(Diagnostic::new(
                "bad_size",
                format!("{path}.size"),
                format!("every side must be above 0 and at most {MAX_COORDINATE}"),
                "Use metres, such as [1, 1, 1].",
            ));
        } else {
            self.shape.check_size(path, self.size, found);
        }
    }
}

pub(crate) fn check_format(format: u32, expected: u32, found: &mut Vec<Diagnostic>) {
    if format != expected {
        found.push(Diagnostic::new(
            "unknown_format",
            "format",
            format!("format {format} is not supported"),
            format!("Write {expected}."),
        ));
    }
}

/// Says what a scene of the first format has to change.
pub(crate) fn check_scene_format(format: u32, found: &mut Vec<Diagnostic>) {
    if format == 1 {
        found.push(Diagnostic::new(
            "unknown_format",
            "format",
            "format 1 had looks that are now materials and rules of each game, and settings that the engine \
             now decides",
            "Write 2. If it has `look.drawn`, `shine`, `fuzz` or `thinness` of a cloth, or `cover` of hair, \
             copy what does the same from `examples/`. Delete `resolution`, `steady`, `many_lamps` and \
             `skip_hidden` from every look: the engine decides them.",
        ));
    } else {
        check_format(format, crate::SCENE_FORMAT, found);
    }
}

pub(crate) fn check_name(path: &str, name: &str, found: &mut Vec<Diagnostic>) {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c);
    if name.is_empty() || name.len() > MAX_NAME_LENGTH || !name.chars().all(allowed) {
        found.push(Diagnostic::new(
            "bad_name",
            path,
            format!("a name has 1 to {MAX_NAME_LENGTH} characters: a-z, 0-9, `_` and `-`"),
            "Rename it, for example `coin_1`.",
        ));
    }
}

pub(crate) fn check_coordinates(path: &str, values: &[f32; 3], found: &mut Vec<Diagnostic>) {
    if !values.iter().all(|value| value.abs() <= MAX_COORDINATE) {
        found.push(Diagnostic::new(
            "out_of_range",
            path,
            format!("every number must be between -{MAX_COORDINATE} and {MAX_COORDINATE}"),
            "Use metres and keep the level near the origin.",
        ));
    }
}

pub(crate) fn check_color(path: &str, color: [f32; 3], found: &mut Vec<Diagnostic>) {
    if !color.iter().all(|channel| (0.0..=1.0).contains(channel)) {
        found.push(Diagnostic::new(
            "bad_color",
            path,
            "each channel must be between 0 and 1",
            "Divide 0-255 values by 255.",
        ));
    }
}
