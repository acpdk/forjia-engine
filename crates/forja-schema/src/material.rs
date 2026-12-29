use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};

use crate::scene::check_name;
use crate::{Diagnostic, Scene, unique_names};

/// Most materials of one scene: each one is a program that the graphics card prepares.
pub(crate) const MAX_MATERIALS: usize = 64;
/// Most numbers of one material.
const MAX_NUMBERS: usize = 32;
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
        if self.numbers.len() > MAX_NUMBERS {
            found.push(Diagnostic::new(
                "too_many_material_numbers",
                format!("{at}.numbers"),
                format!("{} numbers, the limit is {MAX_NUMBERS}", self.numbers.len()),
                "Join some in lists of 4, or write in the file those that never change.",
            ));
            return;
        }
        for (name, number) in &self.numbers {
            let at = format!("{at}.numbers.{name}");
            let is_letter = |c: char| c.is_ascii_lowercase();
            let is_right = name.len() <= crate::MAX_NAME_LENGTH
                && name.starts_with(is_letter)
                && name.chars().all(|c| is_letter(c) || c.is_ascii_digit() || c == '_');
            if !is_right {
                found.push(Diagnostic::new(
                    "bad_material_number_name",
                    &at,
                    "it starts with a letter and has a-z, 0-9 and `_`, because the file reads it",
                    "Rename it, for example `heat`.",
                ));
            }
            number.check(&at, found);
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
        for (index, entity) in self.entities.iter().enumerate() {
            let Some(coat) = &entity.material else { continue };
            let at = format!("entities[{index}].material");
            let is_a_shape = entity.model.is_none()
                && entity.sprite.is_none()
                && entity.map.is_none()
                && entity.water.is_none()
                && entity.cloth.is_none()
                && entity.breaks.is_none();
            if !is_a_shape {
                found.push(Diagnostic::new(
                    "material_without_shape",
                    &at,
                    "only a `shape` that does not break can have a material yet",
                    "Remove `material`, or what takes the place of the shape.",
                ));
            }
            let Some(material) = self.materials.get(&coat.name) else {
                found.push(Diagnostic::new(
                    "unknown_material",
                    format!("{at}.name"),
                    format!("`materials` has no `{}`", coat.name),
                    "Add it to `materials` with its file, or use a name from there.",
                ));
                continue;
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
        }
    }
}
