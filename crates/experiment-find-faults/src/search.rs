//! Ways to look for a play that breaks a promise, and how to make it shorter. Nothing here knows
//! which game is played.

use std::collections::BTreeSet;
use std::time::Instant;

use forja_core::{Game, Replay, Status};
use forja_schema::{InputLog, InputSpan, Promises, Scene};
use rand_core::{Rng, SeedableRng};
use rand_pcg::Pcg64Mcg;
use serde_json::Value;

use crate::promises::Watch;

pub const MAX_TICKS: u64 = 1200;

pub struct Rand(Pcg64Mcg);

impl Rand {
    pub fn new(seed: u64) -> Self {
        Self(Pcg64Mcg::seed_from_u64(seed))
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.0.next_u64() % n.max(1)
    }
    /// From 1 to `most`; each doubling is as likely as the others.
    fn length(&mut self, most: u64) -> u64 {
        let share = self.below(1 << 20) as f64 / f64::from(1 << 20);
        ((most as f64).powf(share) as u64).clamp(1, most)
    }
}

pub struct Setup<'a, G: Game> {
    pub game: &'a G,
    pub scene: &'a Scene,
    pub promises: &'a Promises,
}

pub struct Played {
    pub ticks: u64,
    pub broken: Option<(u64, String)>,
    pub cells: BTreeSet<String>,
    pub status: Status,
}

/// Plays until a promise is broken or the end.
pub fn play<G: Game>(setup: &Setup<G>, log: &InputLog, wants_cells: bool) -> Played {
    let mut replay = Replay::new(setup.game, setup.scene, log);
    let mut watch = Watch::new(setup.promises);
    let mut cells = BTreeSet::new();
    watch.look(replay.world()).unwrap();
    while replay.step() {
        let world = replay.world();
        watch.look(world).unwrap();
        if watch.first_broken().is_some() {
            break;
        }
        if wants_cells && world.ticks_played().is_multiple_of(10) {
            let mut cell = String::new();
            exact_values(&serde_json::to_value(&world.state).unwrap(), &mut cell);
            let at = world.bodies.get("player").map(|it| it.position.round().to_array().map(|it| it as i32));
            cells.insert(format!("{cell}{at:?}{}", world.bodies.len()));
        }
    }
    let broken = watch.first_broken();
    Played { ticks: replay.world().ticks_played(), broken, cells, status: replay.status() }
}

/// What is not a measure: whole numbers, flags and names.
fn exact_values(value: &Value, out: &mut String) {
    match value {
        Value::Number(it) if it.is_f64() => {}
        Value::Array(items) => items.iter().for_each(|it| exact_values(it, out)),
        Value::Object(items) => items.values().for_each(|it| exact_values(it, out)),
        other => out.push_str(&format!("{other},")),
    }
}

fn random_control<G: Game>(rand: &mut Rand, span: &mut InputSpan) {
    span.actions.clear();
    span.axes.clear();
    let which = rand.below((G::ACTIONS.len() + G::AXES.len()) as u64) as usize;
    if let Some((name, _)) = G::ACTIONS.get(which) {
        span.actions.insert(name.to_string());
    } else {
        let value = match rand.below(3) {
            0 => -1.0,
            1 => 1.0,
            _ => rand.below(201) as f32 / 100.0 - 1.0,
        };
        span.axes.insert(G::AXES[which - G::ACTIONS.len()].0.to_string(), value);
    }
}

fn random_span<G: Game>(rand: &mut Rand) -> InputSpan {
    let from = rand.below(MAX_TICKS);
    let to = (from + rand.length(480)).min(MAX_TICKS);
    let mut span = InputSpan { from, to, actions: Default::default(), axes: Default::default() };
    random_control::<G>(rand, &mut span);
    span
}

fn log_of(spans: Vec<InputSpan>) -> InputLog {
    InputLog { format: 1, ticks: MAX_TICKS, spans }
}

/// Every control is thrown again each tenth of a second.
fn monkey<G: Game>(rand: &mut Rand) -> InputLog {
    let mut spans = Vec::new();
    for from in (0..MAX_TICKS).step_by(12) {
        let mut span =
            InputSpan { from, to: from + 12, actions: Default::default(), axes: Default::default() };
        for (name, _) in G::ACTIONS {
            if rand.below(2) == 0 {
                span.actions.insert(name.to_string());
            }
        }
        for (name, _) in G::AXES {
            span.axes.insert(name.to_string(), rand.below(3) as f32 - 1.0);
        }
        spans.push(span);
    }
    log_of(spans)
}

/// As a person would: each control is held for a while.
fn holds<G: Game>(rand: &mut Rand) -> InputLog {
    let count = 1 + rand.below(16);
    log_of((0..count).map(|_| random_span::<G>(rand)).collect())
}

/// 1 to 6 small changes, fewer more often.
fn vary<G: Game>(rand: &mut Rand, log: &InputLog) -> InputLog {
    let mut spans = log.spans.clone();
    let mut changes = 1;
    while changes < 6 && rand.below(2) == 0 {
        changes += 1;
    }
    for _ in 0..changes {
        let kind = if spans.is_empty() { 0 } else { rand.below(8) };
        let which = rand.below(spans.len() as u64) as usize;
        let far = rand.length(240);
        let later = rand.below(2) == 0;
        let moved = |at: u64| if later { at + far } else { at.saturating_sub(far) };
        match kind {
            0 | 1 => spans.push(random_span::<G>(rand)),
            2 => drop(spans.remove(which)),
            3 => spans[which].from = moved(spans[which].from),
            4 => spans[which].to = moved(spans[which].to),
            5 => {
                spans[which].from = moved(spans[which].from);
                spans[which].to = moved(spans[which].to);
            }
            6 => random_control::<G>(rand, &mut spans[which]),
            // Everything after a moment comes sooner or later.
            _ => {
                let start = spans[which].from;
                for span in &mut spans {
                    if span.from >= start {
                        span.from = moved(span.from);
                        span.to = moved(span.to);
                    }
                }
            }
        }
        for span in &mut spans {
            span.to = span.to.min(MAX_TICKS);
        }
        spans.retain(|span| span.from < span.to);
        spans.truncate(60);
    }
    log_of(spans)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// Buttons thrown each tenth of a second.
    Monkey,
    /// Random buttons, each held for a while.
    Holds,
    /// The idea: variations of the good play.
    Vary,
    /// Variations that keep those that reached something new, from the good play.
    VaryNew,
    /// The same without a good play to start from.
    NothingNew,
}

pub const WAYS: [Way; 5] = [Way::Monkey, Way::Holds, Way::Vary, Way::VaryNew, Way::NothingNew];

pub struct Found {
    pub log: Option<InputLog>,
    pub why: String,
    pub plays: u64,
    pub ticks: u64,
    pub seconds: f64,
}

pub fn search<G: Game>(setup: &Setup<G>, good: &InputLog, way: Way, seed: u64, most: u64) -> Found {
    let started = Instant::now();
    let mut rand = Rand::new(seed);
    let guided = matches!(way, Way::VaryNew | Way::NothingNew);
    let mut kept = vec![if way == Way::NothingNew { log_of(Vec::new()) } else { good.clone() }];
    let mut seen = play(setup, &kept[0], guided).cells;
    let (mut plays, mut ticks) = (0, 0);
    while ticks < most {
        let log = match way {
            Way::Monkey => monkey::<G>(&mut rand),
            Way::Holds => holds::<G>(&mut rand),
            _ => {
                // Half of the time one of the last ones kept, which are the farthest.
                let count = kept.len() as u64;
                let back = if rand.below(2) == 0 { rand.below(count.min(10)) } else { rand.below(count) };
                vary::<G>(&mut rand, &kept[(count - 1 - back) as usize])
            }
        };
        let played = play(setup, &log, guided);
        plays += 1;
        ticks += played.ticks;
        if let Some((_, why)) = played.broken {
            let seconds = started.elapsed().as_secs_f64();
            return Found { log: Some(log), why, plays, ticks, seconds };
        }
        if guided && !played.cells.is_subset(&seen) {
            seen.extend(played.cells);
            kept.push(log);
        }
    }
    Found { log: None, why: String::new(), plays, ticks, seconds: started.elapsed().as_secs_f64() }
}

/// The name of the promise, which a shorter play must break too.
fn name_of(why: &str) -> &str {
    why.split('`').nth(1).unwrap_or_default()
}

/// Makes the play shorter while it breaks the same promise. Gives it with the plays that it took.
pub fn shorten<G: Game>(setup: &Setup<G>, found: &InputLog, why: &str) -> (InputLog, u64) {
    let mut plays = 0;
    let mut try_it = |mut log: InputLog| -> Option<InputLog> {
        log.spans.retain(|span| span.from < span.to);
        plays += 1;
        let (tick, broken) = play(setup, &log, false).broken?;
        (name_of(&broken) == name_of(why)).then(|| cut(log, tick))
    };
    let mut best = try_it(found.clone()).expect("a play is always the same");
    loop {
        let before = size(&best);
        // Without each hold.
        let mut index = 0;
        while index < best.spans.len() {
            let mut log = best.clone();
            log.spans.remove(index);
            match try_it(log) {
                Some(log) => best = log,
                None => index += 1,
            }
        }
        // Without pieces of time, from large to small.
        let mut length = best.ticks / 2;
        // Smaller pieces take hundreds of plays to gain a few ticks.
        while length > 0 && length >= best.ticks / 48 {
            let mut from = 0;
            while from < best.ticks {
                match try_it(without_time(&best, from, length)) {
                    Some(log) if log.ticks < best.ticks => best = log,
                    _ => from += length,
                }
            }
            length /= 2;
        }
        // Each hold as short as it can be.
        for index in 0..best.spans.len() {
            let mut step = best.spans.get(index).map_or(0, |span| (span.to - span.from) / 2);
            while step > 0 {
                for at_start in [true, false] {
                    let mut log = best.clone();
                    let Some(span) = log.spans.get_mut(index) else { break };
                    if span.to - span.from <= step {
                        continue;
                    }
                    if at_start { span.from += step } else { span.to -= step }
                    if let Some(log) = try_it(log).filter(|log| log.spans.len() == best.spans.len() && log.ticks <= best.ticks) {
                        best = log;
                    }
                }
                step /= 2;
            }
        }
        let after = size(&best);
        // Another round only while it still gains something that is seen.
        if after.1 >= before.1 && after.0 * 100 >= before.0 * 97 {
            return (best, plays);
        }
    }
}

/// Ticks, holds and ticks held.
fn size(log: &InputLog) -> (u64, usize, u64) {
    (log.ticks, log.spans.len(), log.spans.iter().map(|it| it.to - it.from).sum())
}

fn cut(mut log: InputLog, ticks: u64) -> InputLog {
    log.ticks = ticks;
    log.spans.iter_mut().for_each(|span| span.to = span.to.min(ticks));
    log.spans.retain(|span| span.from < span.to);
    log
}

fn without_time(log: &InputLog, from: u64, length: u64) -> InputLog {
    let moved = |at: u64| if at <= from { at } else { at.saturating_sub(length).max(from) };
    let mut log = log.clone();
    log.ticks = moved(log.ticks);
    for span in &mut log.spans {
        (span.from, span.to) = (moved(span.from), moved(span.to));
    }
    log
}
