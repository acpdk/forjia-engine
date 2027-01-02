use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::scene::check_format;
use crate::unique::unique_names;
use crate::{Diagnostic, Entity, Scene};

/// Longest simulation, in ticks.
pub const MAX_TICKS: u64 = 1_000_000;
/// Most spans an input log may hold.
///
/// A stick or a mouse changes in every tick: these are 14 minutes of that, at 120 ticks per second.
pub const MAX_SPANS: usize = 100_000;
/// Most spans multiplied by how many are held at once, so that reading them ends in a reasonable time.
pub const MAX_SPAN_WORK: usize = 1_000_000;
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
    /// How many places of a game with several players are taken, from the first one; without it, all.
    /// A person or a bot that plays alone takes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub players: Option<usize>,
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
        let at_once = self.most_at_once();
        if self.spans.len().saturating_mul(at_once) > MAX_SPAN_WORK {
            found.push(Diagnostic::new(
                "too_many_spans_at_once",
                "spans",
                format!(
                    "{} spans with {at_once} of them at once pass the limit of {MAX_SPAN_WORK}",
                    self.spans.len()
                ),
                "Join the spans that overlap.",
            ));
        }
        if self.players.is_some_and(|players| players == 0 || players > controls.players) {
            found.push(Diagnostic::new(
                "bad_players",
                "players",
                format!("the game has from 1 to {} players", controls.players),
                "`Game::PLAYERS` says how many the game can have. Leave it out for all of them.",
            ));
        }
        let controls = &Controls {
            players: self.players.map_or(controls.players, |there| there.min(controls.players)),
            ..controls.clone()
        };
        for (index, span) in self.spans.iter().enumerate() {
            span.validate(&format!("spans[{index}]"), self.ticks, controls, &mut found);
        }
        found
    }

    /// Whether playing this log in `scene` would take too long.
    pub fn check_work(&self, scene: &Scene) -> Option<Diagnostic> {
        let (entities, most) = (work_of(&scene.entities), Self::most_ticks(scene));
        (self.ticks.min(MAX_TICKS) > most).then(|| {
            Diagnostic::new(
                "too_much_work",
                "ticks",
                format!(
                    "{entities} entities for {} ticks pass the limit of {MAX_ENTITY_TICKS}; one with \
                     physics counts as {PHYSICS_WORK}, and one with cloth or hair as {SOFT_WORK}",
                    self.ticks
                ),
                format!("Use at most {most} ticks with this scene."),
            )
        })
    }

    /// The most ticks of `scene` that a log may play.
    pub fn most_ticks(scene: &Scene) -> u64 {
        MAX_ENTITY_TICKS.checked_div(work_in(scene)).unwrap_or(MAX_TICKS).min(MAX_TICKS)
    }

    /// The most spans that are held in one tick.
    fn most_at_once(&self) -> usize {
        let begin = self.spans.iter().map(|span| (span.from, true));
        let mut changes: Vec<_> =
            begin.chain(self.spans.iter().map(|span| (span.to, false))).collect();
        // In the same tick, those that end come first.
        changes.sort_unstable();
        let (mut now, mut most) = (0_usize, 0);
        for (_, begins) in changes {
            now = if begins { now.saturating_add(1) } else { now.saturating_sub(1) };
            most = most.max(now);
        }
        most
    }

    /// What the first player holds at `tick`.
    pub fn at(&self, tick: u64) -> InputFrame {
        self.of_player(0, tick)
    }

    /// What `player` holds at `tick`.
    pub fn of_player(&self, player: usize, tick: u64) -> InputFrame {
        let is_now =
            |span: &&InputSpan| span.player == player && (span.from..span.to).contains(&tick);
        frame_of(self.spans.iter().filter(is_now))
    }
}

/// How many entities these count as, where those that take more work count as more.
fn work_of(entities: &[Entity]) -> u64 {
    let solids = entities.iter().filter(|entity| entity.physics.is_some()).count() as u64;
    let extra = solids.saturating_mul(PHYSICS_WORK.saturating_sub(1));
    let soft = entities.iter().filter(|it| it.is_soft()).count() as u64;
    let extra = extra.saturating_add(soft.saturating_mul(SOFT_WORK));
    (entities.len() as u64).saturating_add(extra)
}

/// The same for `scene`, where the player has the most of its regions around.
fn work_in(scene: &Scene) -> u64 {
    let regions = scene.regions.as_ref().map_or(0, |regions| regions.most_near(work_of).0);
    work_of(&scene.entities).saturating_add(regions)
}

/// Reads a log from its start to its end, without looking at every span in every tick.
pub struct InputReader<'a> {
    log: &'a InputLog,
    /// Places of the spans that have not begun, with the next one last.
    waiting: Vec<usize>,
    /// Places of those that have begun and not ended, in the order of the file.
    held: BTreeSet<usize>,
}

impl<'a> InputReader<'a> {
    /// At the start of `log`, which must be valid.
    pub fn new(log: &'a InputLog) -> Self {
        let mut waiting: Vec<_> = (0..log.spans.len()).collect();
        waiting.sort_by_key(|place| Reverse(log.spans.get(*place).map(|span| span.from)));
        Self { log, waiting, held: BTreeSet::new() }
    }

    /// Goes on to `tick`, which is never before the last one. Returns the first tick after it at which
    /// what is held may change.
    pub fn go_to(&mut self, tick: u64) -> u64 {
        let span = |place: &usize| self.log.spans.get(*place);
        while self.waiting.last().and_then(span).is_some_and(|span| span.from <= tick) {
            self.held.extend(self.waiting.pop());
        }
        self.held.retain(|place| span(place).is_some_and(|span| span.to > tick));
        let ends = self.held.iter().filter_map(span).map(|span| span.to);
        let starts = self.waiting.last().and_then(span).map(|span| span.from);
        ends.chain(starts).min().unwrap_or(u64::MAX)
    }

    /// What `player` holds now, or nothing if nobody has that place.
    pub fn of_player(&self, player: usize) -> Option<InputFrame> {
        if self.log.players.is_some_and(|players| player >= players) {
            return None;
        }
        let held = self.held.iter().filter_map(|place| self.log.spans.get(*place));
        Some(frame_of(held.filter(|span| span.player == player)))
    }
}

/// What these spans hold together.
fn frame_of<'a>(spans: impl Iterator<Item = &'a InputSpan>) -> InputFrame {
    let mut frame = InputFrame::default();
    for span in spans {
        frame.actions.extend(span.actions.iter().cloned());
        frame.axes.extend(span.axes.iter().map(|(name, value)| (name.clone(), *value)));
    }
    frame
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
