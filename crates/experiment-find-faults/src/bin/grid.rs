//! How high and how fast the player goes when it jumps at each tick while it walks to the lift.
#![allow(missing_docs, clippy::all, clippy::unwrap_used, clippy::arithmetic_side_effects, dead_code)]
#[path = "../climber.rs"]
mod climber;
use forja_core::{Replay, controls_of};
use forja_schema::{parse_input_log, parse_scene};
fn main() {
    for (name, text) in [("flat", include_str!("../../../../games/lift/scenes/flat.json")), ("full", include_str!("../../../../games/lift/scenes/full.json"))] {
        let scene = parse_scene(text).unwrap();
        for x in [0, 1] {
            for jump in 10..60 {
                let log = format!(r#"{{"format":1,"ticks":200,"spans":[{{"from":0,"to":200,"axes":{{"x":{x}}}}},{{"from":{jump},"to":{},"actions":["jump"]}}]}}"#, jump + 1);
                let log = parse_input_log(&log, &controls_of::<climber::Climber>()).unwrap();
                let mut replay = Replay::new(&climber::Climber(0), &scene, &log);
                let (mut start, mut fast, mut high) = (0.0, 0.0f32, 0.0f32);
                while replay.step() {
                    let (tick, player) = (replay.world().ticks_played(), &replay.world().bodies["player"]);
                    if tick == jump { start = player.position.y; }
                    if tick > jump && tick < jump + 70 { fast = fast.max(player.velocity.y); high = high.max(player.position.y - start); }
                }
                println!("{name} x={x} jump={jump} fastest={fast:.3} height={high:.3}");
            }
        }
    }
}
