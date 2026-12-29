//! Seeks formulas of light by itself. It changes small programs at random, tunes their numbers and keeps
//! the best one of each cost, so the answer is a list from the cheapest formula to the most exact one.
//!
//!     cargo run --profile optimized -p forja-judge --example seek -- share 60 1
//!
//! The arguments are what to seek (`share` or `sky`), the seconds and the first random number. The rules
//! of the search are in `docs/formulas.md`.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::print_stdout,
    clippy::needless_range_loop,
    reason = "a tool, not a game"
)]

#[path = "seek/program.rs"]
mod program;
#[path = "seek/target.rs"]
mod target;

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use program::{Program, Random};
use target::{Score, Target};

/// The dearest formula that is kept.
const MOST_COST: usize = 40;
const THREADS: u64 = 4;

type Best = Vec<Option<(Program, Score)>>;

fn main() {
    let options: Vec<String> = std::env::args().skip(1).collect();
    let name = options.first().map_or("share", |it| it);
    let number = |at: usize, or: u64| options.get(at).and_then(|it| it.parse().ok()).unwrap_or(or);
    let (seconds, seed) = (number(1, 60), number(2, 1));
    // Places, skies and materials that the search never sees.
    let [train, unseen] = [false, true].map(|is_unseen| {
        let names = match name {
            "share" | "sky" => return Target::new(name, is_unseen),
            "reflect" => vec!["roughness", "to_eye", "around_of_sky"],
            _ => vec!["contact", "matt"],
        };
        let folder = std::env::var("PICTURES").unwrap();
        Target::from_pictures(
            &format!("{folder}/{name}.{}", ["train", "unseen"][usize::from(is_unseen)]),
            names,
        )
    });
    for (label, values) in train.known().into_iter().zip(unseen.known()) {
        println!(
            "known {:28} seen {} | unseen {}",
            label.0,
            train.score(&label.1),
            unseen.score(&values.1)
        );
    }
    if name == "share" {
        // What people wrote, with the numbers that suit it best: only the form is theirs.
        let mut people = Program::of_people();
        train.tune(&mut people, 200);
        let [seen, new] = [&train, &unseen].map(|it| it.score(&people.run(&it.inputs)));
        println!(
            "known {:28} seen {seen} | unseen {new}",
            format!("tuned form, cost {}", people.cost())
        );
    }
    // Each thread keeps its own list, and seldom takes from another one, so that they try different ways.
    let lists: Vec<Mutex<Best>> =
        (0..THREADS).map(|_| Mutex::new(vec![None; MOST_COST + 1])).collect();
    let tried = AtomicU64::new(0);
    let end = Instant::now() + Duration::from_secs(seconds);
    std::thread::scope(|scope| {
        for thread in 0..THREADS {
            let (train, lists, tried) = (&train, &lists, &tried);
            scope.spawn(move || {
                seek(train, lists, thread as usize, (end, seed * 1000 + thread, tried))
            });
        }
    });
    println!("{} formulas tried", tried.into_inner());
    let lists: Vec<Best> = lists.into_iter().map(|it| it.into_inner().unwrap()).collect();
    let mut last = f32::MAX;
    for cost in 0..=MOST_COST {
        let found = lists.iter().filter_map(|it| it[cost].as_ref());
        let Some((program, score)) = found.min_by(|a, b| a.1.whole.total_cmp(&b.1.whole)) else {
            continue;
        };
        if score.whole >= last * 0.98 {
            continue;
        }
        last = score.whole;
        let values = program.run(&unseen.inputs);
        println!("\ncost {cost}: seen {score} | unseen {}", unseen.score(&values));
        println!("{}", program.to_wgsl(&unseen.names));
    }
}

fn seek(target: &Target, lists: &[Mutex<Best>], own: usize, limits: (Instant, u64, &AtomicU64)) {
    let (end, seed, tried) = limits;
    let best = &lists[own];
    let mut random = Random::new(seed);
    let inputs = target.inputs.len();
    while Instant::now() < end {
        let (parent, other) = {
            let from = if random.below(200) == 0 { random.below(lists.len()) } else { own };
            let best = lists[from].lock().unwrap();
            let kept: Vec<&Program> = best.iter().flatten().map(|it| &it.0).collect();
            let pick = |random: &mut Random| {
                let found = kept.get(random.below(kept.len().max(1)));
                found.map_or_else(|| Program::random(inputs, random), |it| (*it).clone())
            };
            (pick(&mut random), pick(&mut random))
        };
        let mut child =
            if random.below(50) == 0 { Program::random(inputs, &mut random) } else { parent };
        if random.below(5) == 0 {
            child.cross(&other, &mut random);
        }
        // Several steps before the next one is taken from the list, so that it leaves dead ends.
        let mut now = f32::MAX;
        for _ in 0..12 {
            let mut next = child.clone();
            for _ in 0..=random.below(4) {
                next.change(inputs, &mut random);
            }
            let cost = next.cost();
            if cost > MOST_COST {
                continue;
            }
            tried.fetch_add(1, Ordering::Relaxed);
            target.tune(&mut next, 2);
            let mut score = target.score(&next.run(&target.inputs));
            if !score.whole.is_finite() {
                continue;
            }
            let promises = {
                let best = best.lock().unwrap();
                best[cost].as_ref().is_none_or(|it| score.whole < it.1.whole * 1.3)
            };
            if promises {
                target.tune(&mut next, 12);
                score = target.score(&next.run(&target.inputs));
            }
            let mut best = best.lock().unwrap();
            if best[cost].as_ref().is_none_or(|it| score.whole < it.1.whole) {
                best[cost] = Some((next.clone(), score));
            }
            drop(best);
            if score.whole < now || random.below(10) == 0 {
                now = score.whole;
                child = next;
            }
        }
    }
}
