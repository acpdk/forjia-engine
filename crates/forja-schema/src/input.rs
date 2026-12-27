use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::check_format;
use crate::{Diagnostic, Scene};

/// Longest simulation, in ticks.
pub const MAX_TICKS: u64 = 1_000_000;
/// Most spans an input log may hold.
pub const MAX_SPANS: usize = 1_000;
/// Most entities multiplied by ticks, so that every command ends in a reasonable time.
pub const MAX_ENTITY_TICKS: u64 = 100_000_000;

/// The controls of a whole game, written before it is played.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputLog {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// How many ticks to simulate; the `schema` command says how many make one second.
    #[schemars(range(max = MAX_TICKS))]
    pub ticks: u64,
    /// Which actions are held and when; spans may overlap.
    #[schemars(length(max = MAX_SPANS))]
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

    /// Whether playing this log in `scene` would take too long.
    pub fn check_work(&self, scene: &Scene) -> Option<Diagnostic> {
        let entities = scene.entities.len() as u64;
        (entities.saturating_mul(self.ticks) > MAX_ENTITY_TICKS).then(|| {
            Diagnostic::new(
                "too_much_work",
                "ticks",
                format!(
                    "{entities} entities for {} ticks pass the limit of {MAX_ENTITY_TICKS}",
                    self.ticks
                ),
                format!(
                    "Use at most {} ticks with this scene.",
                    MAX_ENTITY_TICKS.checked_div(entities).unwrap_or(MAX_TICKS)
                ),
            )
        })
    }

    /// The first tick after `tick` at which the held actions may change.
    pub fn next_change(&self, tick: u64) -> u64 {
        let edges = self.spans.iter().flat_map(|span| [span.from, span.to]);
        edges.filter(|edge| *edge > tick).min().unwrap_or(u64::MAX)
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
        if let Some(action) = self.actions.iter().find(|name| !known.contains(&name.as_str())) {
            found.push(Diagnostic::new(
                "unknown_action",
                format!("{path}.actions"),
                format!("the game has no action `{action}`"),
                format!("Use one of: {}.", known.join(", ")),
            ));
        }
    }
}
