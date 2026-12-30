use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::{check_format, check_name};
use crate::unique::unique_names;
use crate::{Diagnostic, Value};

/// Most promises of one file.
pub const MAX_PROMISES: usize = 100;

/// What must be true before the first tick of a game and after each one.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Promises {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// Each promise by its name, which the answer repeats, such as `health_never_below_zero`.
    #[serde(deserialize_with = "unique_names")]
    #[schemars(length(min = 1, max = MAX_PROMISES))]
    pub promises: BTreeMap<String, Promise>,
}

/// Something that a value always does. It needs at least one condition, and keeps all that it has.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Promise {
    /// The entity that has the value. Without it and without `tag`, the value is of the game's own state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    /// Every entity with this tag has the value, each on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Where the value is in what `run` shows of the entity or of the state, with dots: `coins`,
    /// `values.health`, or `position.1` for the height. Where it does not exist nothing is
    /// checked. What `run` says of cloth and hair in `soft` cannot be used.
    pub value: String,
    /// The value is a number, and never less than this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_least: Option<f64>,
    /// The value is a number, and never more than this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_most: Option<f64>,
    /// The value is always one of these.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub one_of: Option<Vec<Value>>,
    /// Which way the value may change from one tick to the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
    /// The value is a number, and one tick never moves it further than this, up or down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub most_change: Option<f64>,
    /// The value only changes in a tick with an event of this kind, of any entity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes_with: Option<String>,
}

/// Which way a value may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Changes {
    /// It stays as it began.
    Never,
    /// It is a number that never falls.
    OnlyUp,
    /// It is a number that never rises.
    OnlyDown,
}

impl Promises {
    /// Every rule of the format that this file breaks.
    pub fn validate(&self) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, crate::FORMAT_VERSION, &mut found);
        if self.promises.is_empty() || self.promises.len() > MAX_PROMISES {
            found.push(Diagnostic::new(
                "bad_promise_count",
                "promises",
                format!("{} promises, there must be from 1 to {MAX_PROMISES}", self.promises.len()),
                "Write at least one, and split many into several files.",
            ));
            return found;
        }
        for (name, promise) in &self.promises {
            check_name("promises", name, &mut found);
            promise.validate(&format!("promises.{name}"), &mut found);
        }
        found
    }
}

impl Promise {
    fn validate(&self, path: &str, found: &mut Vec<Diagnostic>) {
        let mut wrong = |code, field: &str, message: &str, fix: &str| {
            found.push(Diagnostic::new(code, format!("{path}{field}"), message, fix));
        };
        if self.entity.is_some() && self.tag.is_some() {
            wrong(
                "entity_and_tag",
                ".tag",
                "it names an entity and a tag",
                "Keep one of them, or write two promises.",
            );
        }
        if self.value.split('.').any(str::is_empty) {
            wrong(
                "bad_value_place",
                ".value",
                "a name between dots is empty",
                "Write the names as `run` shows them, such as `values.health` or `position.1`.",
            );
        }
        let has_condition = self.at_least.is_some()
            || self.at_most.is_some()
            || self.one_of.is_some()
            || self.changes.is_some()
            || self.most_change.is_some()
            || self.changes_with.is_some();
        if !has_condition {
            wrong(
                "empty_promise",
                "",
                "it has no condition, so nothing can break it",
                "Add `at_least`, `at_most`, `one_of`, `changes`, `most_change` or `changes_with`.",
            );
        }
        if self.at_least.zip(self.at_most).is_some_and(|(least, most)| least > most) {
            wrong(
                "bad_limits",
                ".at_least",
                "it is more than `at_most`, so no number keeps both",
                "Make `at_least` the smaller one.",
            );
        }
        if self.one_of.as_ref().is_some_and(Vec::is_empty) {
            wrong(
                "bad_limits",
                ".one_of",
                "no value is in an empty list",
                "Add the values allowed.",
            );
        }
        if self.most_change.is_some_and(|most| most < 0.0) {
            wrong(
                "bad_limits",
                ".most_change",
                "a change is never less than 0",
                "Use a positive number, or `\"changes\": \"never\"`.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::parse_promises;

    #[test]
    fn says_where_each_mistake_of_a_promise_is() {
        let good = json!({"tag": "enemy", "value": "values.health", "at_least": 0, "at_most": 9});
        let file = |promise: &serde_json::Value| {
            json!({"format": 1, "promises": {"a": promise}}).to_string()
        };
        let read = parse_promises(&file(&good)).unwrap();
        assert_eq!(parse_promises(&json!(read).to_string()).unwrap(), read);

        let cases = [
            ("entity", json!("boss"), "entity_and_tag", "promises.a.tag"),
            ("value", json!("values..health"), "bad_value_place", "promises.a.value"),
            ("value", json!(""), "bad_value_place", "promises.a.value"),
            ("at_least", json!(10), "bad_limits", "promises.a.at_least"),
            ("one_of", json!([]), "bad_limits", "promises.a.one_of"),
            ("most_change", json!(-1), "bad_limits", "promises.a.most_change"),
            ("changes", json!("up"), "bad_shape", "promises.a.changes"),
            ("at_lest", json!(1), "bad_shape", "promises.a.at_lest"),
        ];
        for (field, value, code, path) in cases {
            let mut bad = good.clone();
            bad[field] = value;
            let found = parse_promises(&file(&bad)).unwrap_err();
            let found: Vec<_> = found.iter().map(|it| (it.code, it.path.as_str())).collect();
            assert_eq!(found, [(code, path)], "{field}");
        }
        let codes = |text: &str| parse_promises(text).unwrap_err()[0].code;
        assert_eq!(codes(&file(&json!({"value": "coins"}))), "empty_promise");
        assert_eq!(codes(r#"{"format": 1, "promises": {}}"#), "bad_promise_count");
        assert_eq!(codes(r#"{"format": 2, "promises": {}}"#), "unknown_format");
    }
}
