//! Tells how long things that collide as their model take, and how far they end from what is seen.
//! `forms FOLDER` reads the `.made` files there.
#![allow(
    clippy::disallowed_types,
    clippy::unwrap_used,
    clippy::print_stdout,
    missing_docs,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use forja_core::{Form, Forms, Game, Input, Levels, Simulation, Status, World};
use forja_made::Made;
use forja_schema::{Diagnostic, InputFrame, Scene, parse_scene};
use serde_json::{Value, json};

struct Walk;

impl Game for Walk {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];
    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        if let Some(walker) = world.bodies.get_mut("walker") {
            walker.velocity.x = 1.5;
        }
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

fn main() {
    let folder = std::env::args().nth(1).unwrap();
    let mut forms = Forms::default();
    let mut all = BTreeMap::new();
    for name in ["rock", "trunk", "amphora", "brickwall", "ground"] {
        let text = std::fs::read_to_string(format!("{folder}/{name}.made")).unwrap();
        let made = Arc::new(Made::read(&text, 0.0).unwrap());
        let start = Instant::now();
        let fine = made.solid(500_000).unwrap();
        let [low, high] = fine.bounds;
        let surface = start.elapsed().as_secs_f32() * 1000.0;
        let start = Instant::now();
        let count = fine.triangles.len();
        let (depths, width) = (Arc::clone(&made), (high - low).max_element() * 0.005);
        let form = Form::new(fine.bounds, (fine.corners, fine.triangles), move |it| {
            depths.distances(it, width)
        });
        let mesh = start.elapsed().as_secs_f32() * 1000.0;
        let drawn = made.model(500_000).unwrap().bounds;
        let start = Instant::now();
        let parts = form.parts().len();
        println!("{name}: {:.4} times as large as drawn", (high - low) / (drawn[1] - drawn[0]));
        println!(
            "{name}: surface {surface:.0} ms, tree {mesh:.0} ms, {parts} solids {:.0} ms, {count:?} triangles",
            start.elapsed().as_secs_f32() * 1000.0
        );
        forms.insert(format!("{name}.made"), move || Ok(form));
        all.insert(name, (made, low, high));
    }
    let models: BTreeMap<_, _> = all.keys().map(|it| (*it, format!("{it}.made"))).collect();
    let size = |name: &str| (all[name].2 - all[name].1).to_array();
    let camera = json!({"position": [0, 2, 9], "target": [0, 0, 0],
        "projection": {"kind": "orthographic", "height": 5}});
    let solid = |id: String, model: &str, scale: f32, at: [f32; 3], motion: &str, shape: &str| {
        let size = size(model).map(|it| it * scale);
        let mut it = json!({"id": id, "position": at, "size": size, "color": [1, 1, 1], "model": model,
            "physics": {"motion": motion}});
        if shape == "model" {
            it["physics"]["as_model"] = json!(true);
        } else {
            it["shape"] = json!(shape);
        }
        it
    };
    let round = |id: &str, shape: &str, at: [f32; 3], size: [f32; 3], motion: &str| {
        json!({"id": id, "position": at, "size": size, "shape": shape, "color": [1, 1, 1],
            "physics": {"motion": motion}})
    };
    let floor = json!({"id": "floor", "position": [0, -1.5, 0], "size": [60, 1, 60], "color": [1, 1, 1],
        "physics": {"motion": "fixed"}});
    for shape in ["model", "box"] {
        for below in ["rock", "trunk", "amphora", "brickwall", "ground"] {
            let [_, tall, _] = size(below);
            let base =
                solid("base".into(), below, 1.0, [0.0, -1.0 + tall / 2.0, 0.0], "fixed", shape);
            let over = tall - 1.0;
            let things = [
                ("ball 20 cm", round("it", "ball", [0.1, over + 0.5, 0.0], [0.2; 3], "dynamic")),
                ("box 50 cm", round("it", "box", [0.1, over + 0.5, 0.0], [0.5; 3], "dynamic")),
                (
                    "rock 60 cm",
                    solid("it".into(), "rock", 0.33, [0.1, over + 0.5, 0.0], "dynamic", shape),
                ),
                (
                    "amphora 80 cm",
                    solid("it".into(), "amphora", 1.0, [0.1, over + 0.5, 0.0], "dynamic", shape),
                ),
                (
                    "trunk 3 m",
                    solid("it".into(), "trunk", 1.0, [0.1, over + 0.5, 0.0], "dynamic", shape),
                ),
                (
                    "walker",
                    round(
                        "walker",
                        "capsule",
                        [-size(below)[0] / 2.0 + 0.3, over + 1.0, 0.0],
                        [0.5, 1.7, 0.5],
                        "character",
                    ),
                ),
            ];
            for (name, thing) in things {
                run(
                    &forms,
                    &models,
                    &camera,
                    vec![floor.clone(), base.clone(), thing],
                    &format!("{shape} {name} on {below}"),
                );
            }
        }
        let mut pile = vec![
            floor.clone(),
            solid("base".into(), "ground", 1.0, [0.0, 0.0, 0.0], "fixed", shape),
        ];
        pile.extend((0..60).map(|it| {
            let at = [
                (it % 5) as f32 * 0.9 - 2.0,
                2.0 + (it / 25) as f32 * 0.9,
                (it / 5 % 5) as f32 * 0.9 - 2.0,
            ];
            solid(
                format!("p{it}"),
                ["rock", "amphora"][it % 2],
                [0.4, 1.0][it % 2],
                at,
                "dynamic",
                shape,
            )
        }));
        run(&forms, &models, &camera, pile, &format!("{shape} 60 rocks and amphoras on ground"));
    }
}

fn run(
    forms: &Forms,
    models: &BTreeMap<&str, String>,
    camera: &Value,
    entities: Vec<Value>,
    name: &str,
) {
    let scene = json!({"format": 1, "seed": 1, "camera": camera, "models": models, "background": [0, 0, 0],
        "physics": {"space": "3d"}, "entities": entities});
    let scene = parse_scene(&scene.to_string()).unwrap();
    let none = BTreeMap::new();
    let start = Instant::now();
    let mut game = Simulation::new(&Walk, Levels { first: &scene, others: &none, forms });
    let begun = start.elapsed().as_secs_f32() * 1000.0;
    let input = Input::from(&InputFrame::default());
    let mut times = Vec::new();
    for _ in 0..600 {
        let start = Instant::now();
        game.step(&input);
        times.push(start.elapsed().as_secs_f32() * 1000.0);
    }
    let last = times[480..].iter().sum::<f32>() / 120.0;
    let mean = times.iter().sum::<f32>() / 600.0;
    times.sort_by(f32::total_cmp);
    let last_one = game
        .world()
        .bodies
        .iter()
        .next_back()
        .map(|(id, it)| (id.clone(), it.position, it.velocity.length()))
        .unwrap();
    println!(
        "{name}: start {begun:.0} ms; a tick {mean:.3} ms, at the end {last:.3}, 99% {:.2}, worst {:.2}; {last_one:.2?}",
        times[594], times[599]
    );
}
