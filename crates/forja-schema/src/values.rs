use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};

use crate::Diagnostic;
use crate::scene::check_name;

/// Most values of one entity.
pub const MAX_VALUES: usize = 64;
/// Most letters of a text.
pub const MAX_VALUE_TEXT: usize = 256;
/// Furthest from 0 that a number may be: beyond it a 64-bit float loses units.
pub const MAX_VALUE_NUMBER: f64 = 9_007_199_254_740_991.0;

/// Something that only the rules of the game understand: a number, `true` or `false`, or a text.
#[derive(Clone, Debug, PartialEq, Deserialize, JsonSchema)]
#[serde(untagged, expecting = "expected a number, true, false or a text")]
pub enum Value {
    /// Yes or no, such as whether a door is locked.
    Flag(bool),
    /// An amount, such as the health.
    Number(#[schemars(range(min = -MAX_VALUE_NUMBER, max = MAX_VALUE_NUMBER))] f64),
    /// A word, such as the item that a chest holds.
    Text(#[schemars(length(max = MAX_VALUE_TEXT))] String),
}

impl Value {
    /// The number; nothing when it is of another kind.
    pub fn as_number(&self) -> Option<f64> {
        if let Self::Number(number) = self { Some(*number) } else { None }
    }

    /// Whether it is `true`; nothing when it is of another kind.
    pub fn as_flag(&self) -> Option<bool> {
        if let Self::Flag(flag) = self { Some(*flag) } else { None }
    }

    /// The text; nothing when it is of another kind.
    pub fn as_text(&self) -> Option<&str> {
        if let Self::Text(text) = self { Some(text) } else { None }
    }
}

/// JSON tells the kinds apart. The bytes that a hash reads do not, so there the kind goes first.
impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if serializer.is_human_readable() {
            return match self {
                Self::Flag(flag) => flag.serialize(serializer),
                Self::Number(number) => number.serialize(serializer),
                Self::Text(text) => text.serialize(serializer),
            };
        }
        match self {
            Self::Flag(flag) => (0_u8, flag).serialize(serializer),
            Self::Number(number) => (1_u8, number).serialize(serializer),
            Self::Text(text) => (2_u8, text).serialize(serializer),
        }
    }
}

impl From<bool> for Value {
    fn from(flag: bool) -> Self {
        Self::Flag(flag)
    }
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Self::Number(number)
    }
}

impl From<i32> for Value {
    fn from(number: i32) -> Self {
        Self::Number(number.into())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.to_string())
    }
}

pub(crate) fn check_values(
    path: &str,
    values: &BTreeMap<String, Value>,
    found: &mut Vec<Diagnostic>,
) {
    if values.len() > MAX_VALUES {
        found.push(Diagnostic::new(
            "too_many_values",
            path,
            format!("{} values, the limit is {MAX_VALUES}", values.len()),
            "Keep only the ones the rules look for.",
        ));
        return;
    }
    for (name, value) in values {
        check_name(path, name, found);
        let mistake = match value {
            Value::Number(number) if number.is_nan() || number.abs() > MAX_VALUE_NUMBER => {
                format!("a number goes from -{MAX_VALUE_NUMBER} to {MAX_VALUE_NUMBER}")
            }
            Value::Text(text) if text.chars().count() > MAX_VALUE_TEXT => {
                format!("a text has at most {MAX_VALUE_TEXT} letters")
            }
            _ => continue,
        };
        found.push(Diagnostic::new(
            "bad_value",
            format!("{path}.{name}"),
            mistake,
            "Use a smaller one; what the player reads goes in `texts`.",
        ));
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Scene, parse_scene};

    fn read(values: serde_json::Value) -> Result<Scene, Vec<Diagnostic>> {
        let camera = json!({"position": [0, 1, 1], "target": [0, 0, 0],
            "projection": {"kind": "orthographic", "height": 1}});
        let door = json!({"id": "door", "position": [0, 0, 0], "size": [1, 1, 1],
            "color": [1, 1, 1], "values": values});
        let scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0], "camera": camera,
            "entities": [door]});
        parse_scene(&scene.to_string())
    }

    #[test]
    fn reads_and_writes_each_kind_of_value() {
        let limit = "é".repeat(MAX_VALUE_TEXT);
        let scene = read(json!({"locked": true, "health": 3, "speed": -0.5, "key": "gold",
            "most": MAX_VALUE_NUMBER, "long": limit}))
        .unwrap();
        let values = &scene.entities[0].values;
        assert_eq!(values["locked"], true.into());
        assert_eq!(values["health"].as_number(), Some(3.0));
        assert_eq!(values["speed"].as_number(), Some(-0.5));
        assert_eq!(values["key"], "gold".into());
        assert_eq!(parse_scene(&json!(scene).to_string()).unwrap(), scene);
    }

    #[test]
    fn says_where_each_mistake_of_a_value_is() {
        let many: BTreeMap<_, _> = (0..=MAX_VALUES).map(|it| (format!("v{it}"), 1)).collect();
        let path = "entities[0].values";
        for (values, code, place) in [
            (json!({"Health": 1}), "bad_name", ""),
            (json!({"health": 9_007_199_254_740_993_u64}), "bad_value", ".health"),
            (json!({"key": "x".repeat(MAX_VALUE_TEXT + 1)}), "bad_value", ".key"),
            (json!(many), "too_many_values", ""),
        ] {
            let found = read(values).unwrap_err();
            assert_eq!((found.len(), found[0].code), (1, code));
            assert_eq!(found[0].path, format!("{path}{place}"));
        }
        let found = read(json!({"health": [1, 2]})).unwrap_err();
        assert!(found[0].message.contains("a number, true, false or a text"), "{found:?}");
    }
}
