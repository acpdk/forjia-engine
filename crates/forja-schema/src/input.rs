use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Diagnostic;
use crate::scene::check_format;

/// Longest simulation, in ticks.
pub const MAX_TICKS: u64 = 1_000_000;
/// Most spans an input log may hold.
pub const MAX_SPANS: usize = 1_000;

/// The controls of a whole game, written before it is played.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputLog {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// How many ticks to simulate; 60 ticks are one second.
    pub ticks: u64,
    /// Which actions are held and when; spans may overlap.
    pub spans: Vec<InputSpan>,
}

/// Actions held during a range of ticks.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputSpan {
    /// First tick the actions are held; the first tick of a game is 0.
    pub from: u64,
    /// First tick they are no longer held.
    pub to: u64,
    /// Names of the actions, from the game's own list.
    pub actions: BTreeSet<String>,
}

impl InputLog {
    /// Every rule this log breaks, given the actions the game understands.
    pub fn validate(&self, known_actions: &[&str]) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, &mut found);
        if self.ticks > MAX_TICKS {
            found.push(Diagnostic::new(
                "too_many_ticks",
                "ticks",
                format!("{} ticks, the limit is {MAX_TICKS}", self.ticks),
                "Simulate a shorter part of the game.",
            ));
        }
        if self.spans.len() > MAX_SPANS {
            found.push(Diagnostic::new(
                "too_many_spans",
                "spans",
                format!("{} spans, the limit is {MAX_SPANS}", self.spans.len()),
                "Join neighbouring spans that hold the same actions.",
            ));
            return found;
        }
        for (index, span) in self.spans.iter().enumerate() {
            span.validate(&format!("spans[{index}]"), self.ticks, known_actions, &mut found);
        }
        found
    }

    /// The actions held at `tick`.
    pub fn actions_at(&self, tick: u64) -> BTreeSet<&str> {
        self.spans
            .iter()
            .filter(|span| (span.from..span.to).contains(&tick))
            .flat_map(|span| span.actions.iter().map(String::as_str))
            .collect()
    }
}

impl InputSpan {
    fn validate(&self, path: &str, ticks: u64, known: &[&str], found: &mut Vec<Diagnostic>) {
        if self.from >= self.to || self.to > ticks {
            found.push(Diagnostic::new(
                "bad_span",
                path,
                format!("{}..{} is empty or ends after tick {ticks}", self.from, self.to),
                "Make `from` smaller than `to`, and `to` at most `ticks`.",
            ));
        }
        for action in &self.actions {
            if !known.contains(&action.as_str()) {
                found.push(Diagnostic::new(
                    "unknown_action",
                    format!("{path}.actions"),
                    format!("the game has no action `{action}`"),
                    format!("Use one of: {}.", known.join(", ")),
                ));
            }
        }
    }
}
