use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::check_format;
use crate::unique::unique_names;
use crate::{Diagnostic, Scene};

/// Longest simulation, in ticks.
pub const MAX_TICKS: u64 = 1_000_000;
/// Most spans an input log may hold.
pub const MAX_SPANS: usize = 1_000;
/// Most entities multiplied by ticks, so that every command ends in a reasonable time.
pub const MAX_ENTITY_TICKS: u64 = 100_000_000;

/// An entity with physics counts as this many; measured with piles that fall.
pub const PHYSICS_WORK: u64 = 10;
/// The same for one with cloth or hair.
pub const SOFT_WORK: u64 = 1_000;

/// Largest value of an axis; a stick goes from -1 to 1, a mouse counts further.
pub const MAX_AXIS: f32 = 10_000.0;

/// Names a game gives to what a player can do.
#[derive(Clone, Debug)]
pub struct Controls {
    /// What is held or not, such as `jump`.
    pub actions: Vec<&'static str>,
    /// What has a strength, such as `steer`.
    pub axes: Vec<&'static str>,
    /// How many players the game can have.
    pub players: usize,
}

/// A game with one player and no controls.
impl Default for Controls {
    fn default() -> Self {
        Self { actions: Vec::new(), axes: Vec::new(), players: 1 }
    }
}

/// What a player does during one tick, by the names of [`Controls`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputFrame {
    /// Actions held.
    pub actions: BTreeSet<String>,
    /// Axes away from rest; the others are 0.
    pub axes: BTreeMap<String, f32>,
}

/// The controls of a whole game, written before it is played.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputLog {
    /// Format version; this engine reads 1.
    pub format: u32,
    /// How many ticks to simulate; the `schema` command says how many make one second.
    #[schemars(range(max = MAX_TICKS))]
    pub ticks: u64,
    /// What is held and when. Spans may overlap: actions add up, and the last span in the file
    /// that names an axis decides it.
    #[schemars(length(max = MAX_SPANS))]
    pub spans: Vec<InputSpan>,
}

/// What is held during a range of ticks.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputSpan {
    /// First tick the actions are held; the first tick of a game is 0.
    pub from: u64,
    /// First tick they are no longer held.
    pub to: u64,
    /// Which player holds them in a game with several, from 0.
    #[serde(default, skip_serializing_if = "is_first")]
    pub player: usize,
    /// Names of the actions, from the game's own list.
    #[serde(default)]
    pub actions: BTreeSet<String>,
    /// Values of the axes, from the game's own list: -1 to 1 for sticks and wheels, 0 to 1 for
    /// pedals and triggers, counts per tick for a mouse.
    #[serde(
        default,
        deserialize_with = "unique_names",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub axes: BTreeMap<String, f32>,
}

fn is_first(player: &usize) -> bool {
    *player == 0
}

impl InputLog {
    /// Every rule this log breaks, given the controls the game understands.
    pub fn validate(&self, controls: &Controls) -> Vec<Diagnostic> {
        let mut found = Vec::new();
        check_format(self.format, crate::FORMAT_VERSION, &mut found);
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
            span.validate(&format!("spans[{index}]"), self.ticks, controls, &mut found);
        }
        found
    }

    /// Whether playing this log in `scene` would take too long.
    pub fn check_work(&self, scene: &Scene) -> Option<Diagnostic> {
        let solids = scene.entities.iter().filter(|entity| entity.physics.is_some()).count() as u64;
        let extra = solids.saturating_mul(PHYSICS_WORK.saturating_sub(1));
        let soft = scene.entities.iter().filter(|it| it.cloth.is_some() || it.hair.is_some());
        let extra = extra.saturating_add((soft.count() as u64).saturating_mul(SOFT_WORK));
        let entities = (scene.entities.len() as u64).saturating_add(extra);
        (entities.saturating_mul(self.ticks) > MAX_ENTITY_TICKS).then(|| {
            Diagnostic::new(
                "too_much_work",
                "ticks",
                format!(
                    "{entities} entities for {} ticks pass the limit of {MAX_ENTITY_TICKS}; one with \
                     physics counts as {PHYSICS_WORK}, and one with cloth or hair as {SOFT_WORK}",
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

    /// What the first player holds at `tick`.
    pub fn at(&self, tick: u64) -> InputFrame {
        self.of_player(0, tick)
    }

    /// What `player` holds at `tick`.
    pub fn of_player(&self, player: usize, tick: u64) -> InputFrame {
        let mut frame = InputFrame::default();
        let is_now =
            |span: &&InputSpan| span.player == player && (span.from..span.to).contains(&tick);
        for span in self.spans.iter().filter(is_now) {
            frame.actions.extend(span.actions.iter().cloned());
            frame.axes.extend(span.axes.iter().map(|(name, value)| (name.clone(), *value)));
        }
        frame
    }
}

impl InputSpan {
    fn validate(&self, path: &str, ticks: u64, controls: &Controls, found: &mut Vec<Diagnostic>) {
        if self.from >= self.to || self.to > ticks {
            found.push(Diagnostic::new(
                "bad_span",
                path,
                format!("{}..{} is empty or ends after tick {ticks}", self.from, self.to),
                "Make `from` smaller than `to`, and `to` at most `ticks`.",
            ));
        }
        if self.player >= controls.players {
            found.push(Diagnostic::new(
                "unknown_player",
                format!("{path}.player"),
                format!("there is no player {}: the game has {}", self.player, controls.players),
                "Count from 0. `Game::PLAYERS` says how many the game can have.",
            ));
        }
        check_names("action", path, self.actions.iter(), &controls.actions, found);
        check_names("axis", path, self.axes.keys(), &controls.axes, found);
        if !self.axes.values().all(|value| value.abs() <= MAX_AXIS) {
            found.push(Diagnostic::new(
                "bad_axis_value",
                format!("{path}.axes"),
                format!("every value must be between -{MAX_AXIS} and {MAX_AXIS}"),
                "Use -1 to 1 for a stick or a wheel.",
            ));
        }
    }
}

/// Reports the first name the game does not have.
pub(crate) fn check_names<'a>(
    what: &'static str,
    path: &str,
    mut names: impl Iterator<Item = &'a String>,
    known: &[&str],
    found: &mut Vec<Diagnostic>,
) {
    if let Some(name) = names.find(|name| !known.contains(&name.as_str())) {
        let fix = if known.is_empty() {
            "Remove it: this game has none.".to_string()
        } else {
            format!("Use one of: {}.", known.join(", "))
        };
        found.push(Diagnostic::new(
            if what == "action" { "unknown_action" } else { "unknown_axis" },
            path,
            format!("the game has no {what} `{name}`"),
            fix,
        ));
    }
}
