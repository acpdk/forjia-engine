use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};

use crate::scene::check_name;
use crate::{Diagnostic, Scene, Shape, unique_names};

/// Most materials of one scene: each one is a program that the graphics card prepares.
pub(crate) const MAX_MATERIALS: usize = 64;
/// Most numbers of one material.
const MAX_NUMBERS: usize = 32;
/// Most images of one material.
const MAX_IMAGES: usize = 16;
/// Most squares along a side of what bends.
const MAX_CELLS: u32 = 256;
/// Most materials over the picture at once.
pub(crate) const MAX_FILMS: usize = 8;
/// Furthest that a corner may move, in metres.
const MAX_REACH: f32 = 1_000.0;
/// Furthest from 0 that one may be.
const MAX_NUMBER: f32 = 1_000_000.0;

/// How a surface looks, computed for each of its pixels by a function of the game.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Material {
    /// Its `.wgsl` file, with a path like those of `models`. It has the function
    /// `fn surface(at: At, plain: Surface) -> Surface`.
    pub file: String,
    /// The numbers that each entity may change, with what they are when it does not. The function
    /// reads `numbers.heat` for `{"heat": 0.5}`, and a list of 2 to 4 numbers as a `vec2f` to a
    /// `vec4f`. Names have lowercase letters, digits and `_`.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend(
        "maxProperties" = MAX_NUMBERS,
        "propertyNames" = {"pattern": "^[a-z][a-z0-9_]{0,63}$"}
    ))]
    pub numbers: BTreeMap<String, MaterialNumber>,
    /// The images that the function reads, by the name that it gives them, such as
    /// `image_at(moss, soft, at.uv)` for `{"moss": {"file": "moss.png"}}`. One that
    /// `holds` numbers is read with `numbers_at`. All have the same size.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend(
        "maxProperties" = MAX_IMAGES,
        "propertyNames" = {"pattern": "^[a-z][a-z0-9_]{0,63}$"}
    ))]
    pub images: BTreeMap<String, MaterialImage>,
    /// For a file that moves the corners of things, such as waves or grass, with its function
    /// `fn corner(at: At) -> vec3f`, which says where the corner at `at.own` goes. `at.wind` is the wind of the
    /// scene in metres per second, turned as `at.own`, so leaves and grass follow the same wind as cloth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corners: Option<MaterialCorners>,
    /// Whether it reads what the picture has behind it, as glass, water and hot air do, with
    /// `behind_at(picture_at(place))`. It costs more, only shapes can have it, and they leave no shadow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sees_behind: bool,
    /// Whether it reads the numbers that the rules give each place of a thing in `body.grid`, with
    /// `grid_at(place)`, such as how thick smoke is there. Only shapes can have it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads_grid: bool,
    /// Whether it fills the box of a thing, as smoke, a cloud or a flame do, with
    /// `fn inside(at: At, plain: Inside) -> Inside` in place of `surface`. Only boxes can have it, they
    /// leave no shadow, and it costs more the more of the picture they take.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fills: bool,
}

/// How a material moves the corners of things.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialCorners {
    /// Squares along the longest side of a shape: as many as its bends need, because each one takes
    /// time. A model keeps its own corners.
    #[serde(default = "usual_cells")]
    #[schemars(range(min = 1, max = MAX_CELLS))]
    pub cells: u32,
    /// The furthest that it moves one, in metres.
    #[schemars(range(min = 0, max = MAX_REACH))]
    pub reach: f32,
    /// Whether the corners of a box are closer to each other near the camera, for something as large as
    /// the sea or the ground: with the same `cells`, what is near bends in more places.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub near_camera: bool,
}

fn usual_cells() -> u32 {
    32
}

/// An image of a material.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialImage {
    /// Its PNG or JPEG file, with a path like those of `models`.
    pub file: String,
    /// What its pixels are.
    #[serde(default)]
    pub holds: ImageContent,
}

/// What the pixels of an image are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImageContent {
    /// Colours, which the function reads as light.
    #[default]
    Color,
    /// Plain numbers from 0 to 1, such as a relief or how rough it is.
    Numbers,
}

/// The material of an entity.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Coat {
    /// Its name in `materials`.
    pub name: String,
    /// Numbers of the material that are others here. The rules may change them in every tick.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    #[schemars(extend("maxProperties" = MAX_NUMBERS))]
    pub numbers: BTreeMap<String, MaterialNumber>,
}

/// A number of a material, or a list of 2 to 4, such as a colour.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged, expecting = "expected a number or a list of 2 to 4 numbers")]
pub enum MaterialNumber {
    /// One.
    One(f32),
    /// Two, such as a direction on the floor.
    Two([f32; 2]),
    /// Three, such as a colour or a place.
    Three([f32; 3]),
    /// Four.
    Four([f32; 4]),
}

impl MaterialNumber {
    /// Its numbers in order.
    pub fn parts(&self) -> &[f32] {
        match self {
            Self::One(number) => std::slice::from_ref(number),
            Self::Two(numbers) => numbers,
            Self::Three(numbers) => numbers,
            Self::Four(numbers) => numbers,
        }
    }

    fn check(&self, at: &str, found: &mut Vec<Diagnostic>) {
        if !self.parts().iter().all(|part| part.abs() <= MAX_NUMBER) {
            found.push(Diagnostic::new(
                "bad_material_number",
                at,
                format!("it must be between -{MAX_NUMBER} and {MAX_NUMBER}"),
                "Use a smaller number, and multiply it in the material.",
            ));
        }
    }
}

/// JSON tells one number from a list. The bytes that a hash reads do not, so there it is always one.
impl Serialize for MaterialNumber {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::One(number) if serializer.is_human_readable() => number.serialize(serializer),
            _ => self.parts().serialize(serializer),
        }
    }
}

impl From<f32> for MaterialNumber {
    fn from(number: f32) -> Self {
        Self::One(number)
    }
}

impl From<[f32; 3]> for MaterialNumber {
    fn from(numbers: [f32; 3]) -> Self {
        Self::Three(numbers)
    }
}

impl Coat {
    /// Changes a number of the material, for the rules.
    pub fn set(&mut self, name: &str, number: impl Into<MaterialNumber>) {
        self.numbers.insert(name.to_string(), number.into());
    }
}

impl Material {
    fn check(&self, at: &str, found: &mut Vec<Diagnostic>) {
        let is_wrong = |it: &MaterialCorners| {
            !(1..=MAX_CELLS).contains(&it.cells) || !(0.0..=MAX_REACH).contains(&it.reach)
        };
        if self.corners.as_ref().is_some_and(is_wrong) {
            found.push(Diagnostic::new(
                "bad_material_corners",
                format!("{at}.corners"),
                format!("`cells` goes from 1 to {MAX_CELLS}, and `reach` from 0 to {MAX_REACH}"),
                "Use 32 cells, and the metres that `corner` moves the furthest corner.",
            ));
        }
        if self.fills && (self.sees_behind || self.corners.is_some()) {
            found.push(Diagnostic::new(
                "fill_with_a_surface",
                at,
                "one that `fills` has no surface to bend with `corners` or to see through with `sees_behind`",
                "Remove them, or make another material for the surface.",
            ));
        }
        if self.numbers.len() > MAX_NUMBERS {
            found.push(Diagnostic::new(
                "too_many_material_numbers",
                format!("{at}.numbers"),
                format!("{} numbers, the limit is {MAX_NUMBERS}", self.numbers.len()),
                "Join some in lists of 4, or write in the file those that never change.",
            ));
            return;
        }
        if self.images.len() > MAX_IMAGES {
            found.push(Diagnostic::new(
                "too_many_material_images",
                format!("{at}.images"),
                format!("{} images, the limit is {MAX_IMAGES}", self.images.len()),
                "Put several numbers in the channels of one, or several images side by side in one.",
            ));
        }
        let numbers = self.numbers.keys().map(|name| ("numbers", name));
        for (field, name) in numbers.chain(self.images.keys().map(|name| ("images", name))) {
            let is_letter = |c: char| c.is_ascii_lowercase();
            let is_right = name.len() <= crate::MAX_NAME_LENGTH
                && name.starts_with(is_letter)
                && name.chars().all(|c| is_letter(c) || c.is_ascii_digit() || c == '_');
            if !is_right {
                found.push(Diagnostic::new(
                    "bad_material_name",
                    format!("{at}.{field}.{name}"),
                    "it starts with a letter and has a-z, 0-9 and `_`, because the file reads it",
                    "Rename it, for example `heat`.",
                ));
            }
        }
        for (name, number) in &self.numbers {
            number.check(&format!("{at}.numbers.{name}"), found);
        }
    }
}

impl Scene {
    pub(crate) fn check_materials(&self, found: &mut Vec<Diagnostic>) {
        if self.materials.len() > MAX_MATERIALS {
            found.push(Diagnostic::new(
                "too_many_materials",
                "materials",
                format!("{} materials, the limit is {MAX_MATERIALS}", self.materials.len()),
                "Join those that only differ in some numbers: each entity has its own.",
            ));
            return;
        }
        for (name, material) in &self.materials {
            check_name("materials", name, found);
            material.check(&format!("materials.{name}"), found);
        }
    }

    pub(crate) fn check_coats(&self, found: &mut Vec<Diagnostic>) {
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(coat) = &entity.material else { continue };
            let at = format!("entities[{index}].material");
            let can_have_one = entity.sprite.is_none()
                && entity.map.is_none()
                && entity.water.is_none()
                && entity.breaks.is_none();
            if !can_have_one {
                found.push(Diagnostic::new(
                    "material_without_shape",
                    &at,
                    "only a `shape`, a `model` or a `land` that does not break, or a `cloth`, can have a material yet",
                    "Remove `material`, or what takes the place of the shape or the model.",
                ));
            }
            let Some(material) = self.check_coat(coat, &at, found) else { continue };
            let is_mesh = entity.model.is_some() || entity.land.is_some() || entity.cloth.is_some();
            if material.sees_behind && is_mesh {
                found.push(Diagnostic::new(
                    "model_that_sees_behind",
                    &at,
                    "only a `shape` can have a material with `sees_behind`",
                    "Give the material to a `shape` in the place of the glass or the water.",
                ));
            }
            if material.fills && (is_mesh || entity.shape != Shape::Box) {
                found.push(Diagnostic::new(
                    "fill_without_box",
                    &at,
                    "only a box can have a material with `fills`",
                    "Give the material to a `shape` that is a box, as large as what fills it.",
                ));
            }
            if material.reads_grid && is_mesh {
                found.push(Diagnostic::new(
                    "model_that_reads_a_grid",
                    &at,
                    "only a `shape` can have a material with `reads_grid`",
                    "Give the material to a `shape`, or put its numbers in an image.",
                ));
            }
        }
        let others = self.other_looks.iter().enumerate();
        let others = others.map(|(index, look)| (format!("other_looks[{index}]"), look));
        for (at, look) in self.look.iter().map(|look| ("look".to_string(), look)).chain(others) {
            self.check_films(&look.films, &at, found);
        }
    }

    fn check_films(&self, films: &[Coat], at: &str, found: &mut Vec<Diagnostic>) {
        if films.len() > MAX_FILMS {
            found.push(Diagnostic::new(
                "too_many_films",
                format!("{at}.films"),
                format!("{} films, the limit is {MAX_FILMS}", films.len()),
                "Join some in one file: each one looks at every pixel of the picture.",
            ));
        }
        for (index, film) in films.iter().enumerate() {
            let at = format!("{at}.films[{index}]");
            if self.check_coat(film, &at, found).is_some_and(|it| !it.sees_behind) {
                found.push(Diagnostic::new(
                    "film_that_sees_nothing",
                    at,
                    format!("the material `{}` does not read the picture", film.name),
                    "Give it `\"sees_behind\": true` in `materials`.",
                ));
            }
        }
    }

    /// The material of a coat, when there is one with that name.
    fn check_coat(&self, coat: &Coat, at: &str, found: &mut Vec<Diagnostic>) -> Option<&Material> {
        let Some(material) = self.materials.get(&coat.name) else {
            found.push(Diagnostic::new(
                "unknown_material",
                format!("{at}.name"),
                format!("`materials` has no `{}`", coat.name),
                "Add it to `materials` with its file, or use a name from there.",
            ));
            return None;
        };
        for (name, number) in &coat.numbers {
            let at = format!("{at}.numbers.{name}");
            number.check(&at, found);
            let expected = material.numbers.get(name).map(|it| it.parts().len());
            if expected != Some(number.parts().len()) {
                let expected = expected.map_or_else(
                    || format!("the material `{}` has no such number", coat.name),
                    |count| format!("the material `{}` has {count} there", coat.name),
                );
                found.push(Diagnostic::new(
                    "wrong_material_number",
                    at,
                    expected,
                    "Write it as in `numbers` of the material.",
                ));
            }
        }
        Some(material)
    }
}
