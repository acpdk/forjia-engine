//! Experiment: plays a scene without rules and says in words what its physics do wrong.
use super::*;
use std::collections::BTreeMap;

/// Kilograms per cubic metre, friction and bounce of what things are made of.
pub const MATERIALS: [(&str, f32, f32, f32); 9] = [
    ("wood", 600.0, 0.5, 0.2), ("metal", 7800.0, 0.4, 0.1), ("stone", 2500.0, 0.7, 0.05),
    ("glass", 2500.0, 0.3, 0.1), ("rubber", 1100.0, 1.0, 0.8), ("ice", 917.0, 0.03, 0.05),
    ("cloth", 200.0, 0.8, 0.0), ("plastic", 950.0, 0.35, 0.4), ("cardboard", 100.0, 0.5, 0.05),
];

#[derive(Default)]
struct Seen {
    path: f32,
    turned: f32,
    window: Vec3,
    peak: f32,
    depth: f32,
    depth_in: String,
    settled: Option<u64>,
    first: Vec3,
    low: f32,
}

pub fn audit(scene: &Scene, seconds: u64) -> Vec<String> {
    let game = Crowd { kind: "pieces".into() };
    let mut play = Simulation::new(&game, scene);
    let ticks = seconds * 120;
    let gravity = scene.physics.as_ref().map_or(0.0, |it| Vec3::from(it.gravity).length());
    let is_free = |it: &Body| it.physics.as_ref().is_some_and(|it| it.motion == Motion::Dynamic);
    let floor = play.world().bodies.values().filter(|it| !is_free(it)).map(|it| it.position.y - it.size.length()).fold(f32::MAX, f32::min);
    let top = play.world().bodies.values().map(|it| it.position.y).fold(f32::MIN, f32::max);
    let mut all: BTreeMap<String, Seen> = BTreeMap::new();
    for (id, body) in play.world().bodies.iter().filter(|it| is_free(it.1)) {
        all.insert(id.clone(), Seen { first: body.position, window: body.position, ..Seen::default() });
    }
    let mut found = Vec::new();
    for id in all.keys() {
        let Some((depth, other)) = play.world().physics().unwrap().deepest(id) else { continue };
        if depth > (play.world().bodies[id].size.min_element() * 0.1).max(0.005) {
            found.push(format!("starts_inside: `{id}` starts {:.0} mm inside `{other}`", depth * 1e3));
        }
    }
    for tick in 1..=ticks {
        let before: BTreeMap<_, _> = play.world().bodies.iter().map(|(id, it)| (id.clone(), it.position)).collect();
        play.step(&(&InputFrame::default()).into());
        if tick == 2 {
            for (id, body) in play.world().bodies.iter().filter(|it| is_free(it.1)) {
                all.entry(id.clone()).or_insert_with(|| Seen { first: body.position, window: body.position, ..Seen::default() });
            }
            all.retain(|id, _| play.world().bodies.contains_key(id));
        }
        let world = play.world();
        for (id, seen) in &mut all {
            let Some(body) = world.bodies.get(id) else { continue };
            if tick + 240 == ticks {
                (seen.path, seen.turned, seen.window) = (0.0, 0.0, body.position);
            }
            seen.path += body.position.distance(before.get(id).copied().unwrap_or(body.position));
            seen.turned += body.spin.length() * body.size.length() / 2.0 / 120.0;
            seen.peak = seen.peak.max(body.velocity.length());
            seen.low = seen.low.min(body.position.y);
            let physics = world.physics().unwrap();
            if !physics.sleeps(id) {
                seen.settled = None;
                // The first second is for what starts a little inside.
                if let Some((depth, other)) = physics.deepest(id).filter(|it| it.0 > seen.depth && tick > 120) {
                    (seen.depth, seen.depth_in) = (depth, other);
                }
            } else if seen.settled.is_none() {
                seen.settled = Some(tick);
            }
        }
    }
    for (id, seen) in &all {
        let body = &play.world().bodies[id];
        let net = body.position.distance(seen.window);
        let smallest = body.size.min_element();
        // Nothing gets faster than falling from the highest place allows, unless something throws it.
        let fair = (2.0 * gravity * (top - floor.max(body.position.y)).max(0.5)).sqrt() * 1.5 + 1.0;
        if body.position.y < floor {
            found.push(format!("fell_out: `{id}` left the level below everything, at {:.0}", body.position.y));
        } else if seen.peak > fair {
            found.push(format!("exploded: `{id}` reached {:.0} m/s and falling explains {fair:.0}: it starts inside something, or its mass is very different from what it touches", seen.peak));
        } else if seen.settled.is_none() && seen.path + seen.turned > 0.05 && net < (seen.path + seen.turned) * 0.2 {
            found.push(format!("trembles: `{id}` moved {:.0} mm in 2 s and went {:.0} mm", (seen.path + seen.turned) * 1e3, net * 1e3));
        } else if seen.settled.is_none() && net > 0.02 {
            found.push(format!("still_moving: `{id}` goes {:.2} m/s after {seconds} s", net / 2.0));
        }
        if seen.depth > (smallest * 0.1).max(0.02) {
            found.push(format!("inside: `{id}` was {:.0} mm inside `{}`", seen.depth * 1e3, seen.depth_in));
        }
    }
    found
}

/// Scenes with one planted mistake each, and some without.
pub fn cases() -> Vec<(&'static str, &'static str, Scene)> {
    let floor = || entity("floor".into(), [0.0, -0.5, 0.0], [40.0, 1.0, 40.0], "box", "fixed");
    let make = |things: Vec<serde_json::Value>| {
        let mut all = vec![floor()];
        all.extend(things);
        build(all, false, serde_json::json!({}))
    };
    let thing = |id: &str, at, size, shape: &str, density: f32| {
        let mut it = entity(id.into(), at, size, shape, "dynamic");
        it["physics"]["density"] = serde_json::json!(density);
        it
    };
    let mut table: Vec<_> = [[-0.9, -0.4], [0.9, -0.4], [-0.9, 0.4], [0.9, 0.4]].iter().enumerate()
        .map(|(n, [x, z])| thing(&format!("leg{n}"), [*x, 0.35, *z], [0.1, 0.7, 0.1], "box", 600.0)).collect();
    table.push(thing("top", [0.0, 0.73, 0.0], [2.0, 0.06, 1.0], "box", 600.0));
    table.push(thing("cup", [0.0, 0.81, 0.0], [0.08, 0.1, 0.08], "box", 2500.0));
    let mut fast = thing("bullet", [0.0, 5.0, 0.0], [0.1; 3], "ball", 1000.0);
    fast["velocity"] = serde_json::json!([0, -300, 0]);
    vec![
        ("", "a wall of 20 bricks", make((0..20).map(|i| thing(&format!("brick{i:02}"), [(i % 5) as f32 * 0.42 + (i / 5 % 2) as f32 * 0.21, 0.1 + (i / 5) as f32 * 0.2, 0.0], [0.4, 0.2, 0.2], "box", 2000.0)).collect())),
        ("", "a table with a cup", make(table)),
        ("", "a ball that falls 5 m", make(vec![thing("ball", [0.0, 5.0, 0.0], [0.4; 3], "ball", 500.0)])),
        ("", "a heap of 60 boxes", make((0..60).map(|i| thing(&format!("box{i:02}"), [(i % 3) as f32 * 0.7, 0.5 + (i / 9) as f32, (i / 3 % 3) as f32 * 0.7], [0.5; 3], "box", 600.0)).collect())),
        ("starts_inside", "two boxes in the same place", make(vec![thing("one", [0.0, 0.5, 0.0], [1.0; 3], "box", 600.0), thing("two", [0.05, 0.55, 0.0], [1.0; 3], "box", 600.0)])),
        ("starts_inside", "20 boxes in one box of space", make((0..20).map(|i| thing(&format!("box{i:02}"), [i as f32 * 0.01, 0.5 + i as f32 * 0.02, 0.0], [1.0; 3], "box", 600.0)).collect())),
        ("inside", "20 tonnes of metal on a cardboard box", make(vec![thing("box", [0.0, 0.2, 0.0], [0.4; 3], "box", 20.0), thing("block", [0.0, 1.2, 0.0], [1.4, 1.4, 1.4], "box", 22000.0)])),
        ("fell_out", "a box beside the floor", make(vec![thing("lost", [21.0, 1.0, 0.0], [1.0; 3], "box", 600.0)])),
        ("starts_inside", "a post that starts half in the floor", make(vec![thing("post", [0.0, 0.0, 0.0], [0.3, 2.0, 0.3], "box", 600.0)])),
        ("trembles", "a heap of 300 pieces", {
            let mut wholes: Vec<_> = (0..15).map(|i| { let mut it = thing(&format!("w{i:02}"), [(i % 4) as f32 * 2.2, 3.0, (i / 4) as f32 * 2.2], [2.0; 3], "box", 1000.0); it["tags"] = serde_json::json!(["whole"]); it["breaks"] = serde_json::json!({"pieces": 20}); it }).collect();
            wholes.truncate(15);
            make(wholes)
        }),
        ("still_moving", "a crate on a slope of ice", {
            let mut slope = entity("slope".into(), [10.0, 0.0, 0.0], [60.0, 1.0, 10.0], "box", "fixed");
            slope["rotation"] = serde_json::json!([0, 0, 5]);
            slope["physics"]["friction"] = serde_json::json!(0.0);
            let mut crate_ = thing("crate", [20.0, 2.6, 0.0], [1.0; 3], "box", 600.0);
            crate_["physics"]["friction"] = serde_json::json!(0.0);
            build(vec![slope, crate_], false, serde_json::json!({}))
        }),
    ]
}

/// Slow things that must go on: how far each one goes in 5 seconds.
pub fn slow() {
    for (name, count, speed, lift) in [
        ("alone 0.15 m/s", 0, 0.15, false), ("alone 0.3 m/s", 0, 0.3, false),
        ("pushes a row of 200 at 0.2 m/s", 200, 0.2, false),
        ("over a floor of 200 boxes at 0.2 m/s", 201, 0.2, false),
        ("over a floor of 200 boxes at 0.3 m/s", 201, 0.3, false),
        ("200 boxes on a lift at 0.05 m/s", 200, 0.0, true),
    ] {
        let mut all = vec![entity("floor".into(), [0.0, -0.5, 0.0], [200.0, 1.0, 200.0], "box", if lift { "kinematic" } else { "fixed" })];
        for i in 0..count.min(200) {
            all.push(entity(format!("box{i:03}"), [(i % 20) as f32, 0.5, (i / 20) as f32], [1.0; 3], "box", "dynamic"));
        }
        let at = if count == 201 { [2.0, 1.25, 4.0] } else { [-1.5, 0.25, 4.0] };
        if !lift {
            let mut ball = entity("ball".into(), at, [0.5; 3], "ball", "dynamic");
            ball["physics"]["friction"] = serde_json::json!(0.0);
            all.push(ball);
        }
        let scene = build(all, false, serde_json::json!({}));
        let game = Slow(speed, lift);
        let mut play = Simulation::new(&game, &scene);
        let of = |play: &Simulation<Slow>| play.world().bodies.get(if lift { "box105" } else { "ball" }).unwrap().position;
        (0..240).for_each(|_| drop(play.step(&(&InputFrame::default()).into())));
        let from = of(&play);
        (0..600).for_each(|_| drop(play.step(&(&InputFrame::default()).into())));
        println!("{name}: {:.3} m in 5 s", of(&play).distance(from));
    }
}

struct Slow(f32, bool);

impl Game for Slow {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];
    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        if world.tick() == 240 && !self.1 {
            world.bodies.get_mut("ball").unwrap().velocity.x = self.0;
        }
        if self.1 {
            world.bodies.get_mut("floor").unwrap().velocity.y = 0.05;
        }
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}
