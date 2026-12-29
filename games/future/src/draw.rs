//! What pictures take, on the software driver. `draw first none|memo|ahead` or `draw light <look>`.

use std::collections::BTreeMap;
use std::time::Instant;

use forja_core::{Input, Simulation};
use forja_render::{Art, Renderer};
use serde_json::json;

use crate::game::{self, Yard};
use crate::ms;

const SIZE: (u32, u32) = (640, 360);

pub fn draw(kind: &str, mode: &str) {
    match kind {
        "first" => first(mode),
        "light" => light(mode, false),
        "room" => light(mode, true),
        other => panic!("unknown {other}"),
    }
}

/// Each picture of a play in which things break, and those that show one more broken than before.
fn first(mode: &str) {
    let scene = game::scene(0, 0, 64, serde_json::Value::Null);
    let inputs = game::inputs(360, Some("fire"));
    forja_pieces::set_memo(mode != "none");
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { breaks: std::env::var_os("UNREADY").is_none(), ..Art::default() }).unwrap();
    let mut play = Simulation::new(&Yard, &scene);
    let broken = |it: &Simulation<'_, Yard>| it.world().events_total();
    let (mut calm, mut breaking, mut prepared) = (Vec::new(), Vec::new(), Vec::new());
    let (mut shown, mut ready) = (0, 0);
    for (tick, frame) in inputs.iter().enumerate() {
        play.step(&Input::from(frame));
        if tick % 2 != 0 {
            continue;
        }
        let picture = forja_cli::experiment_frame::<Yard>(play.world());
        let start = Instant::now();
        renderer.draw(&picture, SIZE.0, SIZE.1).unwrap();
        let time = start.elapsed();
        if broken(&play) > shown { &mut breaking } else { &mut calm }.push(time);
        shown = broken(&play);
        if mode == "ahead" {
            let mut ahead = play.fork();
            (0..30).for_each(|_| { ahead.step(&Input::from(frame)); });
            if broken(&ahead) > ready.max(shown) {
                ready = broken(&ahead);
                let picture = forja_cli::experiment_frame::<Yard>(ahead.world());
                let start = Instant::now();
                renderer.draw(&picture, 60, 60).unwrap();
                prepared.push(start.elapsed());
            }
        }
    }
    let all = |it: &[std::time::Duration]| it.iter().map(|it| ms(*it)).collect::<Vec<_>>();
    println!("{}", json!({"mode": mode, "breaking_ms": all(&breaking), "preparing_ms": all(&prepared),
        "calm_ms": crate::spread(calm.into_iter().skip(3).collect())}));
}

/// What the light costs in each picture while the player moves: how often it is computed again.
fn light(look: &str, is_room: bool) {
    let look: serde_json::Value = serde_json::from_str(look).unwrap();
    let scene = {
        let mut scene = game::scene(0, if is_room { 120 } else { 0 }, 64, look.clone());
        if is_room {
            let room = json!({"id":"room","room":true,"position":[0,3,-8],"size":[40,8,18],"color":[1,1,1]});
            scene.entities.push(serde_json::from_value(room).unwrap());
        }
        scene
    };
    // Nobody moves near the room: only what falls in it changes its light.
    let inputs = if is_room { vec![Default::default(); 600] } else { game::inputs(300, None) };
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&Art { breaks: std::env::var_os("UNREADY").is_none(), ..Art::default() }).unwrap();
    let mut play = Simulation::new(&Yard, &scene);
    let mut parts: BTreeMap<&str, Vec<std::time::Duration>> = BTreeMap::new();
    let mut rooms = Vec::new();
    for (tick, frame) in inputs.iter().enumerate() {
        play.step(&Input::from(frame));
        if tick < 60 || tick % 2 != 0 {
            continue;
        }
        let picture = forja_cli::experiment_frame::<Yard>(play.world());
        let start = Instant::now();
        let stages = renderer.draw_in_stages(&picture, SIZE.0, SIZE.1).unwrap();
        parts.entry("whole").or_default().push(start.elapsed());
        for (name, time) in stages.unwrap_or_default() {
            if name == "rooms" {
                rooms.push(ms(time));
            }
            parts.entry(name).or_default().push(time);
        }
    }
    let parts: BTreeMap<_, _> = parts.into_iter().map(|(it, times)| (it, crate::spread(times))).collect();
    let rooms = rooms.iter().map(|it: &f64| it.round() as u32).collect::<Vec<_>>();
    println!("{}", json!({"look": look, "rooms_ms_of_each_picture": rooms, "parts_ms": parts}));
}
