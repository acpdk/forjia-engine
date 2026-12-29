//! `keep INPUTS [--entity ID]...`: plays `scenes/keep.json` and prints how it ended.
use forja_core::{Replay, controls_of};
use forja_schema::{parse_input_log, parse_scene};
use keep::Keep;
use serde_json::json;

fn main() {
    let mut args = std::env::args().skip(1);
    let inputs = args.next().expect("the file of inputs");
    let shown: Vec<String> = args.filter(|it| it != "--entity").collect();
    let scene = parse_scene(&std::fs::read_to_string("scenes/keep.json").unwrap()).unwrap();
    let inputs = std::fs::read_to_string(inputs).unwrap();
    let inputs = parse_input_log(&inputs, &controls_of::<Keep>()).unwrap();
    let mut replay = Replay::new(&Keep, &scene, &inputs);
    replay.run_until(u64::MAX);
    let world = replay.world();
    println!("{}", json!({"status": replay.status(), "tick": world.tick(), "state": serde_json::to_value(&world.state).unwrap(),
        "health": keep::health(world, "player")}));
    println!("last events:");
    let events: Vec<_> = world.events().collect();
    for event in events.iter().rev().take(40).rev() {
        println!("{}", json!(event));
    }
    for id in &shown {
        println!("{id}: {}", json!(world.bodies.get(id)));
    }
}
