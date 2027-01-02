//! What the rules see of cloth and hair.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use forja_core::{Game, Input, Quat, Replay, SoftReport, Status, Vec3, World, first_divergence};
use forja_schema::{Diagnostic, InputLog, Scene, parse_scene};
use serde_json::{Value, json};

type Rule = fn(&mut World<()>);

/// Runs one rule every tick.
struct OneRule<const TICKS: u32>(Rule);

impl<const TICKS: u32> Game for OneRule<TICKS> {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];
    const TICKS_PER_SECOND: u32 = TICKS;

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, _: &Input<Self>) {
        (self.0)(world);
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

fn nothing(_: &mut World<()>) {}

fn scene(wind: Value, entities: Value) -> Scene {
    let mut scene = json!({
        "format": 2, "seed": 1, "background": [0, 0, 0], "physics": {"space": "3d"},
        "camera": {"position": [0, 0, 9], "target": [0, 0, 0],
                   "projection": {"kind": "orthographic", "height": 1}},
        "entities": entities
    });
    if !wind.is_null() {
        scene["wind"] = wind;
    }
    parse_scene(&scene.to_string()).unwrap()
}

/// An entity called `thing` with `extra` fields.
fn thing(position: [f32; 3], size: [f32; 3], extra: Value) -> Value {
    let mut entity = json!({"id": "thing", "position": position, "size": size, "color": [1, 1, 1]});
    entity.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    entity
}

/// Plays `seconds` and hands over the world after each tick.
fn watch(scene: &Scene, seconds: f32, rule: Rule, mut see: impl FnMut(&World<()>)) {
    let (game, ticks) = (OneRule::<120>(rule), (seconds * 120.0) as u64);
    let inputs = InputLog { format: 1, ticks, players: None, spans: Vec::new() };
    let mut replay = Replay::new(&game, scene, &inputs);
    while replay.step() {
        see(replay.world());
    }
}

/// The points of `thing` after `seconds`, and how it is.
fn after(scene: &Scene, seconds: f32, rule: Rule) -> (Vec<Vec3>, usize, SoftReport) {
    let mut last = None;
    watch(scene, seconds, rule, |world| {
        let soft = world.soft_thing("thing").unwrap();
        last = Some((soft.points.to_vec(), soft.row, soft.report()));
    });
    last.unwrap()
}

fn middle(points: &[Vec3]) -> Vec3 {
    points.iter().copied().sum::<Vec3>() / points.len() as f32
}

#[test]
fn a_cloth_hangs_from_what_holds_it_without_stretching() {
    for (held, size) in [
        ("top", [2.0, 3.0]),
        ("top_corners", [2.0, 1.0]),
        ("left", [1.5, 1.0]),
        ("corners", [3.0, 2.0]),
    ] {
        let cloth = json!({"cloth": {"held": held}});
        let [width, height] = size;
        let scene =
            scene(Value::Null, json!([thing([0.0, 5.0, 0.0], [width, height, 0.1], cloth)]));
        let (points, row, report) = after(&scene, 10.0, nothing);
        let (right, bottom) = (row - 1, points.len() - row);
        let corners =
            [(0, -1.0, 1.0), (right, 1.0, 1.0), (bottom, -1.0, -1.0), (bottom + right, 1.0, -1.0)];
        for (index, x, y) in corners {
            let place = Vec3::new(x * width / 2.0, 5.0 + y * height / 2.0, 0.0);
            let is_held = match held {
                "top" | "top_corners" => y > 0.0,
                "left" => x < 0.0,
                _ => true,
            };
            if is_held {
                assert!(points[index].distance(place) < 1e-4, "{held}: {}", points[index]);
            }
        }
        assert!(report.stretch < 0.07, "{held}: {report:?}");
        assert!(report.fastest < 0.1, "{held} comes to rest: {report:?}");
        assert!(report.low.y > 5.0 - (width + height), "{held}: {report:?}");
    }
}

#[test]
fn a_cloth_falls_on_things_and_none_of_it_goes_inside() {
    for (shape, size) in [("ball", [1.0; 3]), ("box", [1.0; 3]), ("capsule", [0.6, 1.4, 0.6])] {
        let half = size[1] / 2.0;
        let scene = scene(
            Value::Null,
            json!([
                {"id": "floor", "position": [0, -0.5, 0], "size": [9, 1, 9], "color": [1, 1, 1],
                 "physics": {"motion": "fixed"}},
                {"id": "table", "shape": shape, "position": [0, half, 0], "size": size,
                 "color": [1, 1, 1], "physics": {"motion": "fixed"}},
                // It lies flat.
                thing([0.0, half + 1.0, 0.0], [1.6, 1.6, 0.1],
                      json!({"rotation": [-90, 0, 0], "cloth": {"held": "nothing"}}))
            ]),
        );
        let (points, _, report) = after(&scene, 4.0, nothing);
        assert!(report.high.y > size[1] - 0.1, "it stays on top: {shape} {report:?}");
        assert!(report.low.y < size[1] - 0.4 && report.low.y > 0.0, "{shape}: {report:?}");
        let center = Vec3::new(0.0, half, 0.0);
        for point in points {
            let at = (point - center).abs();
            let is_out = match shape {
                "box" => at.max_element() >= half,
                "ball" => at.length() >= half,
                _ => (at - Vec3::Y * at.y.min(0.4)).length() >= 0.3,
            };
            assert!(is_out, "{shape}: {point}");
        }
    }
}

#[test]
fn a_flag_hangs_without_wind_and_flaps_with_it() {
    let flag =
        || json!([thing([0.0, 5.0, 0.0], [1.5, 1.0, 0.1], json!({"cloth": {"held": "left"}}))]);
    let (points, row, _) = after(&scene(Value::Null, flag()), 8.0, nothing);
    assert!(points[row - 1].y < 4.9, "its free corner falls: {}", points[row - 1]);
    assert!(points[row - 1].x < 0.0, "and hangs near the pole: {}", points[row - 1]);
    let wind = |gusts| json!({"direction": [1, 0, 0], "speed": 9, "gusts": gusts});
    let mut corner = Vec::new();
    watch(&scene(wind(0.5), flag()), 8.0, nothing, |world| {
        let soft = world.soft_thing("thing").unwrap();
        corner.push(soft.points[soft.row - 1]);
        assert!(soft.report().stretch < 0.2, "{:?}", soft.report());
    });
    let late = &corner[360..];
    let mean = middle(late);
    let shake = late.iter().map(|it| (it.z - mean.z).abs()).fold(0.0, f32::max);
    assert!(mean.x > 0.3, "the wind holds it up: {mean}");
    assert!(shake > 0.1, "{shake}");
}

#[test]
fn cloth_and_hair_are_the_same_in_every_play_and_part_of_the_hash() {
    let wind = json!({"direction": [1, 0, 0.3], "speed": 6, "gusts": 1});
    let with = |extra| scene(wind.clone(), json!([thing([0.0, 1.0, 0.0], [0.3; 3], extra)]));
    let inputs = InputLog { format: 1, ticks: 60, players: None, spans: Vec::new() };
    for extra in [json!({"cloth": {}}), json!({"hair": {"length": 0.2}})] {
        let scene = with(extra);
        let game = OneRule::<120>(nothing);
        assert_eq!(first_divergence(&game, &scene, &inputs).unwrap(), None);
        let hash = |ticks| {
            let mut replay = Replay::new(&game, &scene, &inputs);
            replay.run_until(ticks);
            // The tick is in the hash too, so it is the points that are compared.
            let soft = replay.world().soft_thing("thing").unwrap();
            (replay.world().hash().unwrap(), soft.points.to_vec())
        };
        assert_ne!(hash(1).1, hash(60).1);
        let other = with(json!({"cloth": {"stiffness": 1}}));
        let mut replay = Replay::new(&game, &other, &inputs);
        replay.run_until(60);
        assert_ne!(replay.world().hash().unwrap(), hash(60).0);
    }
}

#[test]
fn ticks_of_any_length_hang_a_cloth_alike() {
    fn low<const TICKS: u32>() -> SoftReport {
        let cloth = json!({"cloth": {"held": "top_corners"}});
        let scene = scene(Value::Null, json!([thing([0.0, 5.0, 0.0], [2.0, 2.0, 0.1], cloth)]));
        let inputs =
            InputLog { format: 1, ticks: u64::from(TICKS) * 5, players: None, spans: Vec::new() };
        let game = OneRule::<TICKS>(nothing);
        let mut replay = Replay::new(&game, &scene, &inputs);
        while replay.step() {}
        replay.world().soft_thing("thing").unwrap().report()
    }
    let reports = [low::<30>(), low::<120>(), low::<480>(), low::<1000>()];
    for report in reports {
        assert!((report.low - reports[1].low).length() < 0.05, "{reports:?}");
        assert!(report.stretch < 0.05, "{reports:?}");
    }
}

/// Runs at 5 metres per second and turns around.
fn run(world: &mut World<()>) {
    let turn = Quat::from_rotation_y(world.tick() as f32 * 0.01);
    let hero = world.bodies.get_mut("hero").unwrap();
    hero.position.x += 5.0 / 120.0;
    hero.rotation = turn;
}

#[test]
fn what_is_worn_goes_with_who_wears_it_and_trails_behind() {
    let hero = json!({"id": "hero", "position": [0, 1, 0], "size": [0.5, 2, 0.5], "shape": "capsule",
                      "color": [1, 1, 1], "physics": {"motion": "kinematic"}});
    let worn = json!({"cloth": {}, "worn": {"by": "hero"}});
    let scene = scene(Value::Null, json!([hero, thing([0.0, 1.2, -0.4], [0.6, 1.2, 0.1], worn)]));
    watch(&scene, 2.0, run, |world| {
        let (hero, cape) = (&world.bodies["hero"], &world.bodies["thing"]);
        let place = hero.position + hero.rotation * Vec3::new(0.0, 0.2, -0.4);
        assert!(cape.position.distance(place) < 1e-3, "{} {place}", cape.position);
        let soft = world.soft_thing("thing").unwrap();
        let corner = cape.position + cape.rotation * Vec3::new(-0.3, 0.6, 0.0);
        assert!(soft.points[0].distance(corner) < 1e-3);
        for point in soft.points {
            let at = *point - hero.position;
            let from_axis = Vec3::new(at.x, at.y - at.y.clamp(-0.75, 0.75), at.z).length();
            assert!(from_axis > 0.24, "it is not inside: {from_axis}");
        }
    });
    let straight: Rule = |world| {
        world.bodies.get_mut("hero").unwrap().position.z += 5.0 / 120.0;
    };
    let (points, row, _) = after(&scene, 2.0, straight);
    let (top, bottom) = (middle(&points[..row]), middle(&points[points.len() - row..]));
    assert!(bottom.z < top.z - 0.3, "it flies behind: {top} {bottom}");
}

#[test]
fn what_appears_elsewhere_takes_its_cloth_with_it() {
    let jump: Rule = |world| {
        if world.tick() == 300 {
            world.bodies.get_mut("thing").unwrap().position.x += 50.0;
        }
    };
    let cloth = json!({"cloth": {}});
    let scene = scene(Value::Null, json!([thing([0.0, 5.0, 0.0], [1.0, 1.0, 0.1], cloth)]));
    watch(&scene, 3.0, jump, |world| {
        if world.tick() > 300 {
            let report = world.soft_thing("thing").unwrap().report();
            assert!(report.low.x > 49.0 && report.fastest < 0.2, "{report:?}");
        }
    });
}

#[test]
fn rules_hang_change_and_take_away_a_cloth() {
    let rule: Rule = |world| {
        let tick = world.tick();
        let body = world.bodies.get_mut("thing").unwrap();
        match tick {
            10 => body.cloth.as_mut().unwrap().stiffness = 1.0,
            20 => body.size.x = 2.0,
            30 => body.cloth = None,
            _ => {}
        }
    };
    let cloth = json!({"cloth": {"held": "left"}});
    let scene = scene(Value::Null, json!([thing([0.0, 5.0, 0.0], [1.0, 1.0, 0.1], cloth)]));
    watch(&scene, 0.5, rule, |world| {
        let report = world.soft_thing("thing").map(|it| it.report());
        match world.tick() {
            11 => assert!(report.unwrap().fastest > 0.4, "it goes on falling"),
            21 => assert!(report.unwrap().high.x > 0.99 && report.unwrap().fastest < 0.4),
            31 => assert!(report.is_none()),
            _ => {}
        }
    });
}

#[test]
fn hair_falls_around_the_head_and_never_inside() {
    let head = |hair| json!([thing([0.0, 1.7, 0.0], [0.17, 0.24, 0.2], json!({"hair": hair}))]);
    let is_out =
        |point: Vec3| ((point - Vec3::Y * 1.7) / Vec3::new(0.085, 0.12, 0.1)).length() > 1.0;
    let mut heights = Vec::new();
    for (length, stiffness) in [(0.4, 0.0), (0.4, 0.3), (0.4, 1.0), (0.03, 0.8)] {
        let hair = json!({"length": length, "stiffness": stiffness});
        let (points, row, report) = after(&scene(Value::Null, head(hair)), 1.0, nothing);
        assert!(points.iter().skip(1).step_by(row).all(|it| is_out(*it)));
        assert!(points.iter().all(|it| it.y < 1.9 + length), "{report:?}");
        assert!(report.stretch < 0.06, "{report:?}");
        assert!(report.fastest < 0.25, "it has already fallen: {report:?}");
        let inside =
            points.iter().enumerate().filter(|(index, it)| index % row > 0 && !is_out(**it));
        assert_eq!(inside.count(), 0);
        heights.push(middle(&points).y);
    }
    assert!(heights[0] < 1.55, "long hair falls below the head: {heights:?}");
    assert!(heights[0] < heights[2] - 0.03, "stiff hair falls less: {heights:?}");
}

#[test]
fn hair_moves_with_the_wind_and_with_who_wears_it() {
    let hair = json!({"hair": {"length": 0.4, "stiffness": 0.1}});
    let head = json!([thing([0.0, 1.7, 0.0], [0.17, 0.24, 0.2], hair)]);
    let still = middle(&after(&scene(Value::Null, head.clone()), 2.0, nothing).0);
    let wind = json!({"direction": [1, 0, 0], "speed": 8, "gusts": 0.5});
    let blown = middle(&after(&scene(wind, head.clone()), 2.0, nothing).0);
    assert!(blown.x > still.x + 0.05, "{still} {blown}");
    let walk: Rule = |world| world.bodies.get_mut("thing").unwrap().position.x += 4.0 / 120.0;
    let walked = middle(&after(&scene(Value::Null, head), 2.0, walk).0) - Vec3::X * 8.0;
    assert!(walked.x < still.x - 0.03, "it stays behind: {still} {walked}");
}

#[test]
fn a_lock_of_the_game_goes_where_it_is_combed_and_falls_where_it_is_not_tied() {
    let lock = |x: f32, long: f32, tied: f32| {
        json!({"root": [x, 0, 0], "points": [[x * 0.2, 0, 0], [x * 0.2, 0.2, 0]],
            "length_scale": long, "pinned_fraction": tied})
    };
    let locks = json!([lock(1.0, 1.0, 1.0), lock(-1.0, 0.5, 0.0)]);
    let hair = json!({"hair": {"length": 0.44, "stiffness": 0, "guides": locks}});
    let head = json!([thing([0.0, 1.0, 0.0], [0.2, 0.2, 0.2], hair)]);
    let (points, row, report) = after(&scene(Value::Null, head), 2.0, nothing);
    assert_eq!(points.len(), row * 2);
    let (tied, loose) = points.split_at(row);
    let near = |point: Vec3, place: [f32; 3]| point.distance(place.into()) < 0.01;
    // 0.1 metres out, 0.2 up, and on straight.
    assert!(near(tied[row - 1], [0.2, 1.34, 0.0]), "{tied:?}");
    assert!(loose[row - 1].y < 0.9 && loose[row - 1].x < -0.09, "{loose:?}");
    let long: f32 = loose.windows(2).map(|it| it[0].distance(it[1])).sum();
    assert!((long - 0.22).abs() < 0.02 && report.stretch < 0.06, "{long} {report:?}");
}
