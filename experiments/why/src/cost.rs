//! What it costs to ask, and what it would cost to keep the notes in every play.
use std::time::Instant;

use forja_core::why::{Asker, Question};
use forja_core::{Game, Replay};
use forja_schema::{Scene, parse_scene};

#[path = "crowd.rs"]
mod crowd;

/// What the process holds now and held at most, in MB.
fn memory() -> (f64, f64) {
    let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let of = |name: &str| {
        let line = text.lines().find(|it| it.starts_with(name)).unwrap_or("");
        line.split_whitespace().nth(1).and_then(|it| it.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0
    };
    (of("VmRSS:"), of("VmHWM:"))
}

fn one<G: Game>(name: &str, game: &G, scene: &Scene, ticks: u64) {
    let inputs = crowd::idle(ticks);
    let start = Instant::now();
    let mut replay = Replay::new(game, scene, &inputs);
    replay.run_until(u64::MAX);
    let (played, status) = (replay.world().ticks_played(), replay.status());
    let bare = start.elapsed().as_secs_f64();
    drop(replay);
    let before = memory().0;
    let start = Instant::now();
    let mut asker = Asker::new(game, scene, &inputs);
    let noted = start.elapsed().as_secs_f64();
    let (changes, bytes) = (asker.history().changes.len(), asker.history().bytes());
    let start = Instant::now();
    let answer = asker.ask(&Question::Status(None));
    let asked = start.elapsed().as_secs_f64();
    let text: usize = answer.links.iter().map(|it| it.to_string().len() + 1).sum();
    println!(
        "{name}: {played} ticks {status:?}; play {:.3} s; with notes {:.3} s (x{:.1}); then answer {:.3} s with {} trials, {} unfaithful; {changes} changes, {:.2} MB of notes; memory +{:.0} MB at most; answer {} links {text} bytes",
        bare, noted, noted / bare, asked, answer.trials, answer.unfaithful, bytes as f64 / 1e6, memory().1 - before, answer.links.len()
    );
}

pub fn cost(ids: &[String]) {
    let arena = parse_scene(include_str!("../../../games/minimal/scenes/arena.json")).unwrap();
    let flat = parse_scene(include_str!("../../../games/lift/scenes/flat.json")).unwrap();
    match ids[0].as_str() {
        "minimal" => one("minimal", &crate::minimal_good::Collector, &arena, 72_000),
        "lift" => one("lift, 10 min", &crate::lift_good::Climber, &flat, 72_000),
        "crowd100" => one("100 walkers", &crowd::Crowd, &crowd::scene(100, false), 72_000),
        "crowd1000" => one("1000 walkers", &crowd::Crowd, &crowd::scene(1000, false), 7_200),
        _ => one("300 crates", &crowd::Crowd, &crowd::scene(300, true), 7_200),
    }
}
