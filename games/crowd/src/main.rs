//! Experiment: plays scenes with many things and says where the time of each tick goes.
//! Usage: `crowd <scene> <count> [ticks] [repeats]`. The settings are in the environment: see `Tuning`.
#![allow(clippy::all, clippy::disallowed_methods, clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used, clippy::expect_used, missing_docs)]

use forja_core::{Body, Game, Input, Simulation, Status, Vec3, World};
use forja_physics::PHASES;
use forja_schema::*;
use std::time::Instant;

mod audit;

struct Crowd {
    kind: String,
}

impl Game for Crowd {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];
    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        let tick = world.tick();
        if self.kind == "pieces" && tick == 1 {
            for id in world.ids_with_tag("whole") {
                world.break_apart(&id, None);
            }
        }
        // Who walks turns round now and then.
        let angle = (tick / 120) as f32 * 1.9;
        let mut n = 0.0;
        for body in world.bodies.values_mut() {
            if body.physics.as_ref().is_some_and(|it| it.motion == Motion::Character) {
                n += 1.0;
                let way = angle + n;
                // No sines of the system.
                let turn = forja_core::Quat::from_rotation_y(way) * Vec3::X * 3.0;
                body.velocity = Vec3::new(turn.x, body.velocity.y, turn.z);
            }
        }
        if self.kind == "asleep" && tick % 240 == 200 {
            // A few things keep rolling through the ones that rest.
            for body in world.bodies.values_mut().filter(|it: &&mut Body| it.tags.contains("ball")) {
                body.velocity = -body.position.normalize_or_zero() * 8.0;
            }
        }
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

fn entity(id: String, at: [f32; 3], size: [f32; 3], shape: &str, motion: &str) -> serde_json::Value {
    serde_json::json!({"id": id, "position": at, "size": size, "shape": shape, "color": [1, 1, 1], "physics": {"motion": motion}})
}

fn scene(kind: &str, count: usize) -> Scene {
    let mut all = Vec::new();
    let flat = kind.starts_with("2d");
    let wide = 400.0;
    if kind != "2dtiles" {
        all.push(entity("floor".into(), [0.0, -0.5, 0.0], [wide, 1.0, wide], "box", "fixed"));
    }
    let jitter = |i: usize| ((i * 7919) % 101) as f32 / 101.0 - 0.5;
    let mut maps = serde_json::json!({});
    match kind {
        // Columns of 10 boxes that stand.
        "stacks" => {
            for i in 0..count {
                let (column, level) = (i / 10, i % 10);
                let side = ((count / 10) as f32).sqrt().ceil() as usize;
                let at = [(column % side) as f32 * 1.6 - side as f32 * 0.8, 0.5 + level as f32, (column / side) as f32 * 1.6 - side as f32 * 0.8];
                all.push(entity(format!("box{i:05}"), at, [1.0; 3], "box", "dynamic"));
            }
        }
        // Everything falls into one heap between four walls.
        "heap" | "balls" => {
            let side = ((count as f32 / 6.0).sqrt().ceil() as usize).max(4);
            let half = side as f32 * 0.6 + 0.6;
            for (n, (x, z)) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)].into_iter().enumerate() {
                let size = if x != 0.0 { [1.0, 40.0, half * 2.0 + 2.0] } else { [half * 2.0 + 2.0, 40.0, 1.0] };
                all.push(entity(format!("wall{n}"), [x * (half + 0.5), 20.0, z * (half + 0.5)], size, "box", "fixed"));
            }
            for i in 0..count {
                let layer = i / (side * side);
                let at = [
                    (i % side) as f32 * 1.2 - half + 1.2 + jitter(i) * 0.3,
                    1.0 + layer as f32 * 1.3,
                    (i / side % side) as f32 * 1.2 - half + 1.2 + jitter(i + 13) * 0.3,
                ];
                let shape = if kind == "balls" { "ball" } else { "box" };
                all.push(entity(format!("box{i:05}"), at, [0.8; 3], shape, "dynamic"));
            }
        }
        // Everything rests on the floor and ten balls roll through.
        "asleep" => {
            let side = (count as f32).sqrt().ceil() as usize;
            let half = side as f32 * 1.0;
            for i in 0..count {
                let at = [(i % side) as f32 * 2.0 - half, 0.5, (i / side) as f32 * 2.0 - half];
                all.push(entity(format!("box{i:05}"), at, [1.0; 3], "box", "dynamic"));
            }
            for i in 0..10 {
                let mut ball = entity(format!("ball{i}"), [half + 3.0, 0.5, i as f32 * 2.0 - 9.0], [1.0; 3], "ball", "dynamic");
                ball["tags"] = serde_json::json!(["ball"]);
                all.push(ball);
            }
        }
        // One in ten is a character that walks between boxes.
        "walkers" => {
            let side = (count as f32).sqrt().ceil() as usize;
            let half = side as f32 * 0.9;
            for i in 0..count {
                let at = [(i % side) as f32 * 1.8 - half, 0.5, (i / side) as f32 * 1.8 - half];
                if i % 10 == 0 {
                    all.push(entity(format!("who{i:05}"), [at[0], 1.0, at[2]], [0.6, 1.8, 0.6], "capsule", "character"));
                } else {
                    all.push(entity(format!("box{i:05}"), at, [0.9; 3], "box", "dynamic"));
                }
            }
        }
        // Things that break in the first tick, 20 pieces each.
        "pieces" => {
            let things = count / 20;
            let side = (things as f32).sqrt().ceil() as usize;
            for i in 0..things {
                let at = [(i % side) as f32 * 2.2, 3.0 + jitter(i), (i / side) as f32 * 2.2];
                let mut whole = entity(format!("whole{i:05}"), at, [2.0; 3], "box", "dynamic");
                whole["tags"] = serde_json::json!(["whole"]);
                whole["breaks"] = serde_json::json!({"pieces": 20});
                all.push(whole);
            }
        }
        "2dheap" | "2dtiles" => {
            let side = ((count as f32).sqrt() * 1.5).ceil() as usize;
            let half = side as f32 * 0.6 + 0.6;
            if kind == "2dtiles" {
                let columns = side * 2 + 6;
                let row = |solid: bool| if solid { "#".repeat(columns) } else { format!("#{}#", ".".repeat(columns - 2)) };
                let mut rows: Vec<String> = (0..60).map(|_| row(false)).collect();
                rows.push(row(true));
                maps = serde_json::json!({"level": {"sheet": "s", "tiles": {"#": "a"}, "rows": rows}});
                let _ = &maps;
            }
            for x in [-1.0, 1.0] {
                all.push(entity(format!("wall{x}"), [x * (half + 0.5), 50.0, 0.0], [1.0, 100.0, 1.0], "box", "fixed"));
            }
            for i in 0..count {
                let at = [(i % side) as f32 * 1.2 - half + 1.2 + jitter(i) * 0.3, 1.0 + (i / side) as f32 * 1.2, 0.0];
                all.push(entity(format!("box{i:05}"), at, [0.8; 3], "box", "dynamic"));
            }
        }
        _ => panic!("unknown scene"),
    }
    build(all, flat, maps)
}

fn build(all: Vec<serde_json::Value>, flat: bool, _: serde_json::Value) -> Scene {
    let text = serde_json::json!({
        "format": 1, "seed": 1, "background": [0, 0, 0],
        "camera": {"position": [0, 5, 20], "target": [0, 0, 0], "projection": {"kind": "orthographic", "height": 10}},
        "physics": {"space": if flat { "2d" } else { "3d" }},
        "entities": all,
    });
    parse_scene(&text.to_string()).unwrap_or_else(|found| panic!("{:?}", &found[..found.len().min(3)]))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "audit" {
        for (wanted, name, scene) in audit::cases() {
            let start = Instant::now();
            let found = audit::audit(&scene, 10);
            let kinds: std::collections::BTreeSet<_> = found.iter().filter_map(|it| it.split(':').next()).collect();
            let right = if wanted.is_empty() { found.is_empty() } else { kinds.contains(wanted) };
            println!("{} {name}: wanted {wanted:?} ({} ms)", if right { "OK " } else { "BAD" }, start.elapsed().as_millis());
            found.iter().take(3).for_each(|it| println!("      {it}"));
        }
        return;
    }
    if args[1] == "slow" {
        return audit::slow();
    }
    let number = |n: usize, usual: usize| args.get(n).map_or(usual, |it| it.parse().unwrap());
    let (kind, count) = (args[1].clone(), number(2, 1000));
    let (ticks, repeats) = (number(3, 1200), number(4, 3));
    let scene = scene(&kind, count);
    let game = Crowd { kind: kind.clone() };
    // The same play every time, so the shortest time of each tick is the one without noise.
    let mut best = vec![[f64::MAX; PHASES + 1]; ticks];
    let mut hashes = Vec::new();
    let mut shape = String::new();
    for _ in 0..repeats {
        let mut simulation = Simulation::new(&game, &scene);
        forja_physics::take_times();
        let mut kept = std::collections::BTreeMap::new();
        for best in &mut best {
            if std::env::var("MOVERS").is_ok() && simulation.world().tick() as usize + 121 == ticks {
                kept = simulation.world().bodies.clone();
            }
            let start = Instant::now();
            simulation.step(&(&InputFrame::default()).into());
            let whole = start.elapsed().as_secs_f64() * 1e3;
            let times = forja_physics::take_times();
            if whole < best[PHASES] {
                best[..PHASES].copy_from_slice(&times);
                best[PHASES] = whole;
            }
        }
        for (id, was) in kept {
            let Some(now) = simulation.world().bodies.get(&id) else { continue };
            let reach = now.size.length() / 2.0;
            let speed = now.velocity.length() + now.spin.length() * reach;
            let gone = now.position.distance(was.position);
            if speed > 0.025 || gone > 0.002 {
                println!("{id} size {:?} speed {:.4} spin {:.3} gone {:.5} turned {:.4}", now.size, now.velocity.length(), now.spin.length(), gone, now.rotation.angle_between(was.rotation));
            }
        }
        hashes.push(simulation.world().hash().unwrap());
        shape = look(simulation.world());
    }
    let end = best.iter().rev().take(120).map(|it| it[PHASES]).sum::<f64>() / 120.0;
    print!("last second {end:.3} ms: ");
    let mean = |n: usize| best.iter().map(|it| it[n]).sum::<f64>() / ticks as f64;
    let worst = best.iter().max_by(|a, b| a[PHASES].total_cmp(&b[PHASES])).unwrap();
    let late = best.iter().filter(|it| it[PHASES] > 8.333).count();
    let round = |it: f64| (it * 1000.0).round() / 1000.0;
    let means: Vec<_> = (0..PHASES).map(|n| round(mean(n))).collect();
    let worsts: Vec<_> = (0..PHASES).map(|n| round(worst[n])).collect();
    assert!(hashes.iter().all(|it| *it == hashes[0]), "not the same: {hashes:x?}");
    println!(
        "{kind:8} {count:5} mean {:7.3} worst {:7.3} late {late:4} | names {:?} means {means:?} worst {worsts:?} hash {:016x} {shape}",
        mean(PHASES), worst[PHASES], forja_physics::NAMES, hashes[0]
    );
}

/// How the things ended: whether it still looks like good physics.
fn look(world: &World<()>) -> String {
    let free = world.bodies.values().filter(|it| it.physics.as_ref().is_some_and(|it| it.motion == Motion::Dynamic));
    let (mut n, mut moving, mut top, mut lost, mut fast) = (0, 0, 0.0_f32, 0, 0.0_f32);
    for body in free {
        n += 1;
        let speed = body.velocity.length();
        moving += usize::from(speed > 0.01);
        fast = fast.max(speed);
        top = top.max(body.position.y);
        lost += usize::from(body.position.y < 0.0 - 0.05);
    }
    format!("free {n} moving {moving} fastest {fast:.3} top {top:.3} below {lost}")
}
