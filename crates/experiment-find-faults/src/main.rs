//! Experiment: which way finds the faults put on purpose, how soon, and how short the play gets.
//! `experiment-find-faults SEEDS MILLION_TICKS [clean]` writes one JSON line for each search.
#![allow(dead_code, missing_docs, clippy::all, clippy::arithmetic_side_effects, clippy::unwrap_used,
    clippy::expect_used, clippy::indexing_slicing, clippy::disallowed_methods)]

mod climber;
mod collector;
#[path = "../../forja-cli/src/promises.rs"]
mod promises;
mod search;

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use forja_core::{Game, Replay, Status, controls_of};
use forja_schema::{InputLog, parse_input_log, parse_promises, parse_scene};
use search::{Setup, WAYS, play, search, shorten};
use serde_json::json;

const ARENA: [&str; 3] = [
    include_str!("../../../games/minimal/scenes/arena.json"),
    include_str!("../../../games/minimal/inputs/win.json"),
    include_str!("../../../games/minimal/promises.json"),
];
const FLAT: [&str; 3] = [
    include_str!("../../../games/lift/scenes/flat.json"),
    include_str!("../../../games/lift/inputs/flat_win.json"),
    include_str!("../climber-promises.json"),
];
const FULL: [&str; 3] = [
    include_str!("../../../games/lift/scenes/full.json"),
    include_str!("../../../games/lift/inputs/full_win.json"),
    include_str!("../climber-promises.json"),
];

fn one<G: Game>(game: &G, clean: &G, name: &str, files: [&str; 3], fault: u8, way: usize, seed: u64, most: u64) -> String {
    let scene = parse_scene(files[0]).unwrap();
    let good = parse_input_log(files[1], &controls_of::<G>()).unwrap();
    let promises = parse_promises(files[2]).unwrap();
    let setup = Setup { game, scene: &scene, promises: &promises };
    let right = play(&setup, &good, false);
    assert!(right.broken.is_none() && right.status == Status::Won, "{name} {fault}: {:?}", right.broken);
    let found = search(&setup, &good, WAYS[way], seed * 1000 + u64::from(fault), most);
    let mut line = json!({"game": name, "fault": fault, "way": format!("{:?}", WAYS[way]), "seed": seed,
        "found": found.log.is_some(), "plays": found.plays, "ticks": found.ticks, "seconds": found.seconds});
    if let Some(log) = found.log {
        let started = Instant::now();
        let first = play(&setup, &log, false).ticks;
        let (short, plays) = shorten(&setup, &log, &found.why);
        // As the AI would receive it: written, read again and played from the start.
        let text = serde_json::to_string(&short).unwrap();
        let read: InputLog = parse_input_log(&text, &controls_of::<G>()).unwrap();
        let again = play(&setup, &read, false).broken.unwrap();
        // The right game must keep its promises in the same play, or it is not the fault put on purpose.
        let clean = Setup { game: clean, scene: &scene, promises: &promises };
        let is_other = fault > 0 && play(&clean, &short, false).broken.is_some();
        let more = json!({"other_fault": is_other, "first_ticks": first, "first_spans": log.spans.len(), "short_ticks": short.ticks,
            "short_spans": short.spans.len(), "shorten_plays": plays,
            "shorten_seconds": started.elapsed().as_secs_f64(), "why": again.1, "log": short});
        line.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    }
    line.to_string()
}

/// The copies without a fault are the example games: the same hash as in their own tests.
fn check_copies() {
    fn hash<G: Game>(game: &G, files: [&str; 3]) -> u64 {
        let scene = parse_scene(files[0]).unwrap();
        let good = parse_input_log(files[1], &controls_of::<G>()).unwrap();
        let mut replay = Replay::new(game, &scene, &good);
        replay.run_until(u64::MAX);
        replay.world().hash().unwrap()
    }
    assert_eq!(hash(&climber::Climber(0), FLAT), 0xd446_a736_12d4_d5b2);
    assert_eq!(hash(&climber::Climber(0), FULL), 0xc57f_d43f_920e_75a4);
    eprintln!("arena hash {:#x}", hash(&collector::Collector(0), ARENA));
}

/// Plays written by hand that reach the faults that no way found, so they can be found.
fn by_hand() {
    fn fires<G: Game>(game: &G, files: [&str; 3], spans: &str) -> Option<(u64, String)> {
        let scene = parse_scene(files[0]).unwrap();
        let promises = parse_promises(files[2]).unwrap();
        let text = format!(r#"{{"format":1,"ticks":1200,"spans":[{spans}]}}"#);
        let log = parse_input_log(&text, &controls_of::<G>()).unwrap();
        play(&Setup { game, scene: &scene, promises: &promises }, &log, false).broken
    }
    let hold = |from: u64, ticks: u64, what: &str| format!(r#"{{"from":{from},"to":{},{what}}}"#, from + ticks);
    let press = |name: &str| format!(r#""actions":["{name}"]"#);
    let walk = |x: i32| format!(r#""axes":{{"x":{x}}}"#);
    // The guard may be in the way, so each play waits a different time.
    let first = |spans: &dyn Fn(u64) -> Vec<String>, fault: u8| {
        (0..300).step_by(10).find_map(|wait| fires(&collector::Collector(fault), ARENA, &spans(wait).join(",")))
    };
    println!("arena 4: {:?}", first(&|w| vec![hold(w, 120, &press("up")), hold(w + 120, 240, &press("right")),
        hold(w + 360, 120, &press("down")), hold(w + 480, 200, &press("left"))], 4));
    println!("arena 6: {:?}", first(&|w| vec![hold(w, 240, &walk(1)), hold(w + 180, 60, &press("left")), hold(w + 180, 60, &press("right"))], 6));
    println!("arena 8: {:?}", first(&|w| vec![hold(w, 20, &press("left")), hold(w + 20, 262, &press("up")), hold(w + 282, 305, &press("right")),
        hold(w + 587, 420.min(1200 - w - 587), &press("left")), hold(w + 587, 420.min(1200 - w - 587), &press("down"))], 8));
    for stop in (500..640).step_by(5) {
        let spans = [hold(0, 90, &walk(1)), hold(30, 1, &press("jump")), hold(340, stop - 340, &walk(1)), hold(stop, 500, &press("jump"))];
        if let Some(found) = fires(&climber::Climber(6), FLAT, &spans.join(",")) {
            println!("flat 6: {found:?}");
            break;
        }
    }
}

fn speed<G: Game>(game: &G, name: &str, files: [&str; 3]) {
    let scene = parse_scene(files[0]).unwrap();
    let good = parse_input_log(files[1], &controls_of::<G>()).unwrap();
    let promises = parse_promises(files[2]).unwrap();
    let setup = Setup { game, scene: &scene, promises: &promises };
    let time = |run: &dyn Fn() -> u64| {
        let (started, mut ticks) = (Instant::now(), 0);
        while started.elapsed().as_secs_f64() < 1.0 {
            ticks += run();
        }
        ticks as f64 / started.elapsed().as_secs_f64()
    };
    let bare = time(&|| {
        let mut replay = Replay::new(game, &scene, &good);
        replay.run_until(u64::MAX);
        replay.world().ticks_played()
    });
    let watched = time(&|| play(&setup, &good, false).ticks);
    let cells = time(&|| play(&setup, &good, true).ticks);
    eprintln!("{name}: ticks per second {bare:.0}, with promises {watched:.0}, also with cells {cells:.0}");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seeds: u64 = args[1].parse().unwrap();
    let most = (args[2].parse::<f64>().unwrap() * 1e6) as u64;
    let is_clean = args.get(3).is_some_and(|it| it == "clean");
    check_copies();
    if args.get(3).is_some_and(|it| it == "speed") {
        speed(&collector::Collector(0), "arena", ARENA);
        speed(&climber::Climber(0), "flat", FLAT);
        speed(&climber::Climber(0), "full", FULL);
        return;
    }
    if args.get(3).is_some_and(|it| it == "hand") {
        return by_hand();
    }
    let is_hard = args.get(3).is_some_and(|it| it == "hard");
    let mut jobs: Vec<Box<dyn Fn() -> String + Send + Sync>> = Vec::new();
    for seed in 0..seeds {
        for way in if is_hard { 1..4 } else { 0..WAYS.len() } {
            let faults = |all: &[(u8, &str, &str)]| -> Vec<u8> {
                if is_clean { vec![0] } else if is_hard { all.iter().filter(|it| if all.len() == 8 { [4, 6, 8].contains(&it.0) } else { it.0 >= 5 }).map(|it| it.0).collect() } else { all.iter().map(|it| it.0).collect() }
            };
            for fault in faults(collector::FAULTS).into_iter().filter(|_| args.get(4).is_none()) {
                jobs.push(Box::new(move || one(&collector::Collector(fault), &collector::Collector(0), "arena", ARENA, fault, way, seed, most)));
            }
            for fault in faults(climber::FAULTS) {
                jobs.push(Box::new(move || one(&climber::Climber(fault), &climber::Climber(0), "flat", FLAT, fault, way, seed, most)));
            }
            if is_clean {
                jobs.push(Box::new(move || one(&climber::Climber(0), &climber::Climber(0), "full", FULL, 0, way, seed, most)));
            }
        }
    }
    let (next, out) = (AtomicUsize::new(0), Mutex::new(()));
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().unwrap().get() {
            scope.spawn(|| {
                while let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let line = job();
                    let _lock = out.lock().unwrap();
                    println!("{line}");
                }
            });
        }
    });
}
