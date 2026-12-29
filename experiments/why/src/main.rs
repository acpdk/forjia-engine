//! `why faults [ID...]` asks about each fault; `why cost` measures.
use std::time::Instant;

use forja_core::why::{Asker, Key, Question};
use forja_core::{Game, Replay, Status, controls_of};
use forja_schema::{InputLog, InputSpan, Scene, parse_input_log, parse_scene};
use serde_json::{Value, json};

include!(concat!(env!("OUT_DIR"), "/faults.rs"));

const FAULTS: &str = include_str!("../faults.json");

fn main() {
    if std::env::var_os("SHOW").is_none() {
        std::panic::set_hook(Box::new(|_| {}));
    }
    let mut args = std::env::args().skip(1);
    let what = args.next().unwrap_or_default();
    let ids: Vec<String> = args.collect();
    match what.as_str() {
        "faults" => faults(&ids),
        _ => cost::cost(&ids),
    }
}

mod cost;

fn scene_of(game: &str, fault: &Value) -> Scene {
    let text = match game {
        "minimal" => include_str!("../../../games/minimal/scenes/arena.json"),
        _ => include_str!("../../../games/lift/scenes/flat.json"),
    };
    let mut scene: Value = serde_json::from_str(text).unwrap();
    if let Some(id) = fault["entity"].as_str() {
        let all = scene["entities"].as_array_mut().unwrap();
        let entity = all.iter_mut().find(|it| it["id"] == id).unwrap();
        entity[fault["field"].as_str().unwrap()] = fault["value"].clone();
    }
    parse_scene(&scene.to_string()).unwrap()
}

fn inputs_of<G: Game>(fault: &Value) -> InputLog {
    let controls = controls_of::<G>();
    let mut log = match fault["inputs"].as_str() {
        Some("win") => parse_input_log(include_str!("../../../games/minimal/inputs/win.json"), &controls).unwrap(),
        Some(_) => parse_input_log(include_str!("../../../games/lift/inputs/flat_win.json"), &controls).unwrap(),
        None => {
            let ticks = fault["ticks"].as_u64().unwrap();
            let hold = fault["hold"].as_str().map(str::to_string);
            let span = hold.map(|it| InputSpan { from: 0, to: ticks, actions: [it].into(), axes: Default::default() });
            InputLog { format: 1, ticks, spans: span.into_iter().collect() }
        }
    };
    log.ticks = fault["ticks"].as_u64().unwrap_or(log.ticks);
    log
}

fn question_of(ask: &str) -> Question {
    match ask {
        "status" => Question::Status(None),
        "status=won" => Question::Status(Some(Status::Won)),
        _ => {
            let (of, name) = ask.split_once('.').unwrap();
            let name = name.to_string();
            Question::Value(if of == "state" { Key::State(name) } else { Key::Field(of.into(), name) })
        }
    }
}

fn faults(ids: &[String]) {
    let all: Value = serde_json::from_str(FAULTS).unwrap();
    let run_all = |id: &str| ids.is_empty() || ids.iter().any(|it| it == id);
    macro_rules! run {
        ($rules:expr, $id:expr, $line:expr) => {
            let mut all = ["tuned", "held_out"].iter().flat_map(|it| all[*it].as_array().unwrap());
            let good = json!({"game": $id.trim_end_matches("_good"), "ticks": 20000, "ask": "status", "kind": "none"});
            let fault = all.find(|it| it["id"] == $id).unwrap_or(&good);
            if run_all($id) {
                one($rules, $id, fault, $line);
            }
        };
    }
    macro_rules! go { ($($t:tt)*) => { run!($($t)*) } }
    each_fault!(go);
}

fn one<G: Game>(game: &G, id: &str, fault: &Value, line: usize) {
    let scene = scene_of(fault["game"].as_str().unwrap(), fault);
    let inputs = inputs_of::<G>(fault);
    let mut replay = Replay::new(game, &scene, &inputs);
    replay.run_until(u64::MAX);
    let (status, ticks) = (replay.status(), replay.world().ticks_played());
    let start = Instant::now();
    let mut asker = Asker::new(game, &scene, &inputs);
    let question = question_of(fault["ask"].as_str().unwrap());
    let answer = asker.ask(&question);
    let took = start.elapsed();
    let text = answer.links.iter().map(|it| it.to_string()).collect::<Vec<_>>().join("\n");
    let lines: Vec<u64> = answer.links.iter()
        .filter_map(|it| it["line"].as_str()?.rsplit_once(':')?.1.parse().ok()).collect();
    let place = lines.iter().position(|it| *it == line as u64);
    let near = lines.iter().any(|it| it.abs_diff(line as u64) <= 2);
    let of_scene = fault["field"].as_str().map(|it| text.contains(&format!("{}.{it}", fault["entity"].as_str().unwrap())));
    println!("## {id} {} {status:?} after {ticks} ticks; asked {}", fault["kind"], fault["ask"]);
    println!("fault at line {line}; exact link: {place:?}; within 2 lines: {near}; value of the scene: {of_scene:?}; {} links, {} bytes, {} trials, {} unfaithful, {:.1} ms",
        answer.links.len(), text.len(), answer.trials, answer.unfaithful, took.as_secs_f64() * 1e3);
    println!("{text}\n");
}
