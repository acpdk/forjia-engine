//! EXPERIMENT. `future play|predict|cost ...`: see `docs/experiments/future.md`.
#![allow(missing_docs, clippy::all, clippy::disallowed_methods, clippy::disallowed_types)]

mod draw;
mod game;
mod oracle;

use std::collections::BTreeSet;
use std::thread;
use std::time::{Duration, Instant};

use forja_core::{Input, Simulation};
use game::{State, Yard};
use serde_json::json;

const TICK: Duration = Duration::from_nanos(8_333_333);

pub fn ms(time: Duration) -> f64 {
    (time.as_secs_f64() * 1e5).round() / 1e2
}

pub fn spread(mut times: Vec<Duration>) -> serde_json::Value {
    times.sort();
    let at = |share: f64| times.get(((times.len() as f64 * share) as usize).min(times.len().max(1) - 1));
    let at = |share| at(share).copied().map(ms);
    json!({"n": times.len(), "middle": at(0.5), "p99": at(0.99), "longest": at(1.0)})
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let text = |at: usize| arguments.get(at).map(String::as_str).unwrap_or_default();
    let number = |at: usize| text(at).parse::<u64>().unwrap_or(0);
    match text(0) {
        // mode(none|memo|oracle) action(fire|smash|falls) crates horizon ticks
        "play" => play(text(1), text(2), number(3) as u32, number(4), number(5)),
        "predict" => predict(text(1), number(2) as u32, number(3)),
        "draw" => draw::draw(text(1), text(2)),
        other => panic!("unknown {other}"),
    }
}

fn setting(kind: &str, crates: u32) -> (forja_schema::Scene, Option<&str>) {
    let falls = if kind == "falls" { 120 } else { 0 };
    (game::scene(crates, falls, 64, serde_json::Value::Null), (kind != "falls").then_some(kind))
}

/// Plays in real time, so that the other thread has the time that it would have.
fn play(mode: &str, kind: &str, crates: u32, horizon: u64, ticks: u64) {
    let (scene, action) = setting(kind, crates);
    let inputs = game::inputs(ticks, action);
    forja_pieces::set_memo(mode != "none");
    let mut real = Simulation::new(&Yard, &scene);
    let (mut all, mut breaking, mut late) = (Vec::new(), Vec::new(), 0);
    let work = thread::scope(|scope| {
        let oracle = (mode == "oracle").then(|| oracle::start(scope, (&scene).into(), horizon));
        thread::sleep(Duration::from_millis(300));
        let start = Instant::now();
        for (tick, frame) in inputs.iter().enumerate() {
            let due = TICK * tick as u32;
            thread::sleep(due.saturating_sub(start.elapsed()));
            let events = real.world().events_total();
            let begun = Instant::now();
            real.step(&Input::from(frame));
            let time = begun.elapsed();
            if let Some((tell, _)) = &oracle {
                tell.send(frame.clone()).unwrap();
            }
            if real.world().events_total() > events {
                breaking.push(time);
            }
            late += u32::from(time > TICK);
            all.push(time);
        }
        oracle.map(|(tell, thread)| {
            drop(tell);
            (start.elapsed(), thread.join().unwrap())
        })
    });
    let (hits, misses) = forja_pieces::stats();
    let work = work.map(|(length, work)| {
        let mut leads = work.leads.clone();
        leads.sort();
        json!({
            "share_of_a_core": (work.busy.as_secs_f64() / length.as_secs_f64() * 100.0).round() / 100.0,
            "forks": work.forks, "fork_ms": ms(work.fork_time / work.forks.max(1) as u32),
            "longest_fork_ms": ms(work.longest_fork), "followed": work.followed, "guessed": work.guessed,
            "most_behind": work.most_behind,
            "lead_ticks_p10_p50": [leads[leads.len() / 10], leads[leads.len() / 2]],
        })
    });
    println!("{}", json!({"mode": mode, "kind": kind, "crates": crates, "horizon": horizon,
        "tick_ms": spread(all), "breaking_tick_ms": spread(breaking), "late_ticks": late,
        "found": hits, "not_found": misses, "oracle": work,
        "hash": format!("{:016x}", real.world().hash().unwrap())}));
}

/// How often the guess is right, without a clock.
fn predict(kind: &str, crates: u32, ticks: u64) {
    let (scene, action) = setting(kind, crates);
    let inputs = game::inputs(ticks, action);
    let cuts = |world: &forja_core::World<State>| -> BTreeSet<_> {
        world.bodies.values().filter_map(|it| Some(it.piece?.cut.key())).collect()
    };
    let mut worlds = vec![Simulation::new(&Yard, &scene)];
    for frame in &inputs {
        let mut next = worlds.last().unwrap().fork();
        next.step(&Input::from(frame));
        worlds.push(next);
    }
    let (mut stepped, mut seen) = (Simulation::new(&Yard, &scene), BTreeSet::new());
    let mut breaks = Vec::new();
    for (tick, frame) in (1..).zip(&inputs) {
        stepped.step(&Input::from(frame));
        assert_eq!(stepped.world().hash().unwrap(), worlds[tick].world().hash().unwrap(), "a copy differs at {tick}");
        for cut in cuts(stepped.world()) {
            if seen.insert(cut) {
                breaks.push((tick, cut));
            }
        }
    }
    let place = |world: &forja_core::World<State>| world.bodies["player"].position;
    for horizon in [6_usize, 12, 30, 60] {
        let guess = |from: usize| {
            let mut ahead = worlds[from].fork();
            let input = if from == 0 { Default::default() } else { inputs[from - 1].clone() };
            (0..horizon).for_each(|_| { ahead.step(&Input::from(&input)); });
            ahead
        };
        let right = breaks.iter().filter(|(tick, cut)| {
            *tick >= horizon && cuts(guess(tick - horizon).world()).contains(cut)
        });
        let right = right.count();
        let (mut same, mut by_play, mut by_line, mut count) = (0, Vec::new(), Vec::new(), 0);
        for from in (0..worlds.len() - horizon).step_by(17) {
            let (now, then) = (worlds[from].world(), worlds[from + horizon].world());
            let ahead = guess(from);
            same += u32::from(ahead.world().hash().unwrap() == then.hash().unwrap());
            by_play.push(place(ahead.world()).distance(place(then)));
            let seconds = horizon as f32 / 120.0;
            let line = place(now) + now.bodies["player"].velocity * seconds;
            by_line.push(line.distance(place(then)));
            count += 1;
        }
        let error = |mut it: Vec<f32>| {
            it.sort_by(f32::total_cmp);
            json!({"middle": it[it.len() / 2], "p90": it[it.len() * 9 / 10], "longest": it[it.len() - 1]})
        };
        println!("{}", json!({"kind": kind, "horizon_ticks": horizon, "breaks": breaks.len(),
            "breaks_guessed_exactly": right, "worlds_guessed_exactly": f64::from(same) / f64::from(count),
            "error_m_simulating": error(by_play), "error_m_straight_line": error(by_line)}));
    }
}

#[test]
fn look() {
    let (scene, action) = setting("fire", 0);
    let mut play = Simulation::new(&Yard, &scene);
    for frame in game::inputs(150, action) {
        play.step(&Input::from(&frame));
        let w = play.world();
        if let Some(s) = w.bodies.get("shot-1") { if w.tick()>96 && w.tick()<106 { let j=&w.bodies["jar-6"]; println!("{} {:?} {:?} JAR {:?} {:?} {:?}", w.tick(), s.position, s.velocity, j.position, j.velocity, w.touching("shot-1")); } }
    }
    println!("{:?}", play.world().events().collect::<Vec<_>>()); for (k, b) in &play.world().bodies { println!("BODY {k} {:?} {:?} {:?}", b.position, b.velocity, b.breaks) }
}
