//! Only plays, to compare with an engine that cannot be asked: best and middle microseconds per tick.
#![allow(dead_code, unused)]
use std::time::Instant;

use forja_core::{Game, Replay};
use forja_schema::{InputLog, Scene, parse_scene};

#[path = "../../../../games/lift/src/lib.rs"]
mod lift;
#[path = "../../../../games/minimal/src/lib.rs"]
mod minimal;
#[path = "../crowd.rs"]
mod crowd;

fn time<G: Game>(name: &str, game: &G, scene: &Scene, ticks: u64) {
    // `bare NAME TICKS` plays once, to count its instructions.
    let mut args = std::env::args().skip(1);
    let (only, count) = (args.next(), args.next().and_then(|it| it.parse().ok()));
    let (ticks, repeats) = (count.unwrap_or(ticks), if only.is_some() { 1 } else { 15 });
    if only.is_some_and(|it| it != name) {
        return;
    }
    let inputs = InputLog { format: 1, ticks, spans: Vec::new() };
    let mut times: Vec<f64> = (0..repeats)
        .map(|_| {
            let mut replay = Replay::new(game, scene, &inputs);
            let start = Instant::now();
            replay.run_until(u64::MAX);
            start.elapsed().as_secs_f64() * 1e6 / replay.world().ticks_played() as f64
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!("{name} {:.3} {:.3}", times[0], times[times.len() / 2]);
}

fn main() {
    let arena = parse_scene(include_str!("../../../../games/minimal/scenes/arena.json")).unwrap();
    let flat = parse_scene(include_str!("../../../../games/lift/scenes/flat.json")).unwrap();
    time("minimal", &minimal::Collector, &arena, 20000);
    time("lift", &lift::Climber, &flat, 3000);
    time("crowd_1000", &crowd::Crowd, &crowd::scene(1000, false), 300);
    time("physics_300", &crowd::Crowd, &crowd::scene(300, true), 200);
}
