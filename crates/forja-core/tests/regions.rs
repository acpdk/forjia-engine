//! Only the parts of a map near the player are in the game, and nobody notices.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::BTreeMap;

use forja_core::{
    Body, Game, Input, Levels, Replay, Simulation, Status, Vec3, World, first_divergence,
};
use forja_schema::{Diagnostic, InputLog, Scene, Value, parse_region, parse_scene};
use serde_json::json;

type Rule = fn(&mut World<u32>);

/// Runs its rule in every tick.
struct Walk(Rule);

impl Game for Walk {
    type State = u32;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> u32 {
        0
    }
    fn step(&self, world: &mut World<u32>, _: &Input<Self>) {
        (self.0)(world);
    }
    fn enter(&self, world: &mut World<u32>, _: &Scene, _: &BTreeMap<String, Body>) {
        world.bodies.get_mut("hero").unwrap().position.x = 45.0;
    }
    fn status(&self, _: &World<u32>) -> Status {
        Status::Playing
    }
}

/// Enters its level far from every region, and then puts the hero in the first one.
struct EnterFar;

impl Game for EnterFar {
    type State = u32;
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> u32 {
        0
    }
    fn step(&self, world: &mut World<u32>, _: &Input<Self>) {
        match world.tick() {
            9 => world.enter("again"),
            19 => hero(world).position.x = 5.0,
            _ => {}
        }
    }
    fn status(&self, _: &World<u32>) -> Status {
        Status::Playing
    }
}

/// A row of 40 regions of 10 metres with a floor, a crate, a door and a lost dog, and the hero in the
/// first one.
fn scene(physics: bool) -> Scene {
    let motion = |motion: &str| if physics { json!({"motion": motion}) } else { json!(null) };
    let text = json!({"format": 2, "seed": 7, "background": [0, 0, 0], "levels": ["again"],
        "camera": {"position": [0, 1, 9], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 60}},
        "physics": {"space": "3d"},
        "regions": {"side": 10, "distance": 20, "around": "hero", "legend": {"r": "road"},
            "rows": ["r".repeat(40), ".".repeat(40)]},
        "entities": [{"id": "hero", "position": [5, 1, 5], "size": [1, 1, 1], "color": [1, 1, 1],
            "physics": motion("dynamic")}]});
    let mut scene = parse_scene(&text.to_string()).unwrap();
    let thing = |id: &str, position: [f32; 3], size: [f32; 3], how: &str| {
        json!({"id": id, "tags": [id], "position": position, "size": size, "color": [1, 1, 1],
               "physics": motion(how)})
    };
    let region = json!({"format": 2, "entities": [
        thing("floor", [0.0, 0.0, 0.0], [10.0, 1.0, 10.0], "fixed"),
        thing("crate", [2.0, 1.0, 2.0], [1.0; 3], "dynamic"),
        thing("door", [-2.0, 1.0, -2.0], [1.0; 3], "fixed"),
        thing("dog", [0.0, 1.0, 3.0], [1.0; 3], "kinematic")]});
    parse_region(&region.to_string(), "road", &mut scene).unwrap();
    assert_eq!(scene.check_crowds(), None);
    scene
}

fn hero(world: &mut World<u32>) -> &mut Body {
    world.bodies.get_mut("hero").unwrap()
}

fn idle(ticks: u64) -> InputLog {
    InputLog { format: 1, players: None, ticks, spans: Vec::new() }
}

fn step(simulation: &mut Simulation<Walk>, ticks: usize) {
    for _ in 0..ticks {
        assert!(simulation.step(&Input::from(&Default::default())));
    }
}

/// Goes right, 10 metres in each tick, and back when it has gone 300.
fn there_and_back(world: &mut World<u32>) {
    let way = if world.tick() < 30 { 10.0 } else { -10.0 };
    hero(world).position.x += way;
}

#[test]
fn only_the_regions_near_the_player_are_there() {
    let scene = scene(false);
    let game = Walk(|world| hero(world).position.x += 1.0);
    let mut simulation = Simulation::new(&game, &scene);
    let names = |simulation: &Simulation<Walk>| -> Vec<String> {
        simulation.world().regions().filter(|name| name.ends_with("_0")).collect()
    };
    assert_eq!(names(&simulation), ["0_0", "1_0", "2_0"]);
    assert_eq!(simulation.world().bodies.len(), 1 + 3 * 4);
    let door = &simulation.world().bodies["2_0.door"];
    assert_eq!(door.position, Vec3::new(23.0, 1.0, 3.0), "from the middle of its region");
    assert_eq!(simulation.world().ids_with_tag("dog"), ["0_0.dog", "1_0.dog", "2_0.dog"]);

    step(&mut simulation, 100);
    assert_eq!(hero_x(&simulation), 105.0);
    assert_eq!(names(&simulation), ["8_0", "9_0", "10_0", "11_0", "12_0"]);
    step(&mut simulation, 1_000);
    assert_eq!(
        (names(&simulation).len(), simulation.world().bodies.len()),
        (0, 1),
        "it left the map"
    );
}

fn hero_x(simulation: &Simulation<Walk>) -> f32 {
    simulation.world().bodies["hero"].position.x
}

#[test]
fn a_region_comes_back_as_it_was_left() {
    let scene = scene(false);
    let game = Walk(|world| {
        if world.tick() == 0 {
            world.bodies.remove("0_0.crate").unwrap();
            world.bodies.get_mut("0_0.door").unwrap().set("open", true);
            world.bodies.get_mut("1_0.dog").unwrap().velocity = Vec3::X;
        }
        there_and_back(world);
    });
    let mut simulation = Simulation::new(&game, &scene);
    step(&mut simulation, 30);
    let world = simulation.world();
    assert!(!world.bodies.contains_key("0_0.door"));
    assert_eq!(world.body_away("0_0.door").unwrap().flag("open"), Some(true));
    assert_eq!(world.body_away("0_0.dog"), None, "it is as its file says");
    step(&mut simulation, 30);
    let world = simulation.world();
    assert_eq!(hero_x(&simulation), 5.0);
    assert_eq!(world.bodies["0_0.door"].flag("open"), Some(true));
    assert!(!world.bodies.contains_key("0_0.crate"), "what was removed does not come back");
    assert_eq!(world.bodies["1_0.dog"].velocity, Vec3::X);
    assert_eq!(world.bodies["2_0.dog"], Simulation::new(&game, &scene).world().bodies["2_0.dog"]);
}

#[test]
fn what_goes_to_another_region_is_never_twice_nor_lost() {
    let scene = scene(false);
    // The dog follows the hero 25 metres behind, and stays where the hero turns back.
    let game = Walk(|world| {
        there_and_back(world);
        let (tick, x) = (world.tick(), hero(world).position.x);
        if let Some(dog) = world.bodies.get_mut("0_0.dog").filter(|_| tick < 30) {
            dog.position.x = x;
        }
    });
    let mut simulation = Simulation::new(&game, &scene);
    for tick in 0..60 {
        step(&mut simulation, 1);
        let world = simulation.world();
        let dogs = world.ids_with_tag("dog").into_iter().filter(|id| id == "0_0.dog").count();
        let away = usize::from(world.body_away("0_0.dog").is_some());
        assert_eq!(dogs + away, 1, "tick {tick}");
    }
    let world = simulation.world();
    assert_eq!(world.body_away("0_0.dog").unwrap().position.x, 305.0);
    assert!(world.regions().any(|name| name == "0_0"), "its own region is there without it");
}

#[test]
fn who_arrives_from_far_finds_the_floor() {
    let scene = scene(true);
    let game = Walk(|world| {
        if world.tick() == 200 {
            hero(world).position = Vec3::new(255.0, 1.01, 5.0);
        }
    });
    let mut simulation = Simulation::new(&game, &scene);
    step(&mut simulation, 260);
    let world = simulation.world();
    assert!((world.bodies["hero"].position.y - 1.0).abs() < 0.02, "{:?}", world.bodies["hero"]);
    assert_eq!(world.touching("hero"), ["25_0.floor"]);
}

#[test]
fn a_game_with_regions_repeats_and_goes_on_from_a_save() {
    let scene = scene(true);
    let game = Walk(|world| {
        there_and_back(world);
        world.state = world.state.wrapping_add(u32::try_from(world.regions().count()).unwrap());
        if let Some(dog) = world.bodies.get_mut("1_0.dog") {
            dog.velocity.x = 3.0;
        }
    });
    let inputs = idle(80);
    assert!(first_divergence(&game, &scene, &inputs).unwrap().is_none());

    let game = Walk(|world| {
        there_and_back(world);
        world.bodies.remove("3_0.door");
    });
    let scene = self::scene(false);
    let mut whole = Replay::new(&game, &scene, &inputs);
    whole.run_until(u64::MAX);
    for tick in [0, 1, 7, 30, 31, 59] {
        let mut before = Replay::new(&game, &scene, &inputs);
        before.run_until(tick);
        let save = before.world().save().unwrap();
        assert!(save.len() < 40_000, "only the differences are saved: {} bytes", save.len());
        let after = Simulation::resume(&game, &scene, &save).unwrap();
        let rest = idle(80 - tick);
        let mut after = Replay::of(after, &rest);
        after.run_until(u64::MAX);
        assert_eq!(after.world().hash().unwrap(), whole.world().hash().unwrap(), "tick {tick}");
    }
}

#[test]
fn a_thing_that_fell_into_place_is_not_kept_but_one_that_was_pushed_is() {
    let mut scene = scene(true);
    let crate_at = |x: f32, y: f32, id: &str| {
        json!({"id": id, "position": [x, y, 0], "size": [1, 1, 1], "color": [1, 1, 1],
               "physics": {"motion": "dynamic"}})
    };
    let region = json!({"format": 2, "entities": [
        {"id": "floor", "position": [0, 0, 0], "size": [10, 1, 10], "color": [1, 1, 1],
         "physics": {"motion": "fixed"}},
        crate_at(-2.0, 1.02, "settled"), crate_at(2.0, 1.02, "pushed")]});
    parse_region(&region.to_string(), "road", &mut scene).unwrap();
    let game = Walk(|world| match world.tick() {
        50 => world.bodies.get_mut("0_0.pushed").unwrap().velocity.x = 2.0,
        200 => hero(world).position.x = 355.0,
        _ => {}
    });
    let mut simulation = Simulation::new(&game, &scene);
    step(&mut simulation, 199);
    let settled = simulation.world().bodies["0_0.settled"].position;
    assert!(settled.y != 1.02, "it did fall: {settled}");
    step(&mut simulation, 2);
    assert_eq!(simulation.world().body_away("0_0.settled"), None);
    assert!(simulation.world().body_away("0_0.pushed").unwrap().position.x > 7.1);
}

#[test]
fn a_level_starts_with_its_regions_as_their_files_say() {
    let first = scene(true);
    let others: BTreeMap<String, Scene> = [("again".to_string(), first.clone())].into();
    let game = Walk(|world| {
        if world.tick() == 3 {
            world.bodies.remove("0_0.door");
            world.enter("again");
        }
    });
    let levels = Levels { first: &first, others: &others };
    let mut simulation = Simulation::new(&game, levels);
    step(&mut simulation, 4);
    let world = simulation.world();
    assert!(world.regions().any(|name| name == "6_0"), "`enter` moved the hero");
    assert_eq!(world.bodies["4_0.door"].position, Vec3::new(43.0, 1.0, 3.0));
    assert_eq!(world.bodies["2_0.door"].values.get("open"), None::<&Value>);
}

#[test]
fn what_is_on_the_edge_of_its_region_stays_in_it() {
    let mut scene = scene(false);
    let wall = |id: &str, position: [f32; 3]| json!({"id": id, "position": position, "size": [1, 1, 1], "color": [1, 1, 1]});
    let region = json!({"format": 2, "entities": [
        wall("right", [5.0, 0.0, 0.0]), wall("near", [0.0, 0.0, 5.0]), wall("left", [-5.0, 0.0, 0.0])]});
    parse_region(&region.to_string(), "road", &mut scene).unwrap();
    let regions = scene.regions.as_mut().unwrap();
    // Far from the origin the middle of a region is not exact.
    (regions.distance, regions.corner) = (0.0, [99_000.1, 0.0]);
    let game = Walk(|world| {
        hero(world).position.x = 99_005.0 + 10.0 * ((world.tick() / 3) % 7) as f32;
    });
    let mut simulation = Simulation::new(&game, &scene);
    for tick in 0..60 {
        step(&mut simulation, 1);
        let world = simulation.world();
        let regions = world.regions().filter(|name| name.ends_with("_0")).count();
        let ids: Vec<_> = world.bodies.keys().collect();
        assert_eq!(ids.len(), 1 + 3 * regions, "tick {tick}: {ids:?}");
        let is_away = |id: &&str| world.body_away(id).is_some();
        assert_eq!(["0_0.right", "3_0.left"].iter().filter(|id| is_away(id)).count(), 0);
    }
}

#[test]
fn a_save_made_where_no_region_is_keeps_when_the_level_started() {
    let mut scene = scene(false);
    scene.entities[0].position[0] = -900.0;
    let region = json!({"format": 2, "entities": [{"id": "puff", "position": [0, 0, 0],
        "size": [1, 1, 1], "color": [1, 1, 1], "smoke": {"volume": 9, "life": 5, "start": 40}}]});
    parse_region(&region.to_string(), "road", &mut scene).unwrap();
    let others: BTreeMap<String, Scene> = [("again".to_string(), scene.clone())].into();
    let levels = Levels { first: &scene, others: &others };
    let game = EnterFar;
    let mut whole = Simulation::new(&game, levels);
    let step = |simulation: &mut Simulation<EnterFar>| {
        assert!(simulation.step(&Input::from(&Default::default())));
    };
    (0..15).for_each(|_| step(&mut whole));
    assert_eq!(whole.world().regions().count(), 0);
    let mut after = Simulation::resume(&game, levels, &whole.world().save().unwrap()).unwrap();
    assert_eq!(after.world().hash().unwrap(), whole.world().hash().unwrap());
    for _ in 0..10 {
        step(&mut whole);
        step(&mut after);
    }
    assert_eq!(whole.world().bodies["0_0.puff"].smoke.as_ref().unwrap().start, 50);
    assert_eq!(after.world().hash().unwrap(), whole.world().hash().unwrap());
}

#[test]
fn who_wears_a_cloth_is_in_the_same_region() {
    let mut scene = scene(false);
    let thing = |id: &str, more: serde_json::Value| {
        let mut thing =
            json!({"id": id, "position": [0, 1, 0], "size": [1, 1, 1], "color": [1, 1, 1]});
        thing.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        thing
    };
    let region = json!({"format": 2, "entities": [
        thing("guard", json!({})), thing("cape", json!({"cloth": {}, "worn": {"by": "guard"}}))]});
    parse_region(&region.to_string(), "road", &mut scene).unwrap();
    let game = Walk(|world| {
        if world.tick() < 9
            && let Some(guard) = world.bodies.get_mut("1_0.guard")
        {
            guard.position.x += 0.1;
        }
        hero(world).position.x = if (10..20).contains(&world.tick()) { 305.0 } else { 5.0 };
    });
    let mut simulation = Simulation::new(&game, &scene);
    for ticks in [9, 21] {
        step(&mut simulation, ticks);
        let world = simulation.world();
        let [guard, cape] = ["1_0.guard", "1_0.cape"].map(|id| world.bodies[id].position);
        assert!((guard.x - 15.9).abs() < 0.01 && guard.distance(cape) < 0.01, "{guard} {cape}");
        let low = world.soft_thing("1_0.cape").unwrap().report().low.x;
        assert!(low > 14.0, "it only hangs a little behind: {low}");
    }
}

#[test]
fn a_thing_of_no_region_never_goes_away_and_a_copy_of_the_game_goes_on_as_it() {
    let scene = scene(false);
    let game = Walk(|world| {
        if world.tick() == 0 {
            // As the tiles that break away from the map `ground`.
            let lump = Body { position: Vec3::new(5.0, 1.0, 5.0), ..Body::default() };
            world.bodies.insert("ground.0.3".to_string(), lump);
        }
        there_and_back(world);
    });
    let mut simulation = Simulation::new(&game, &scene);
    step(&mut simulation, 25);
    assert!(simulation.world().bodies.contains_key("ground.0.3"));
    let mut copy = simulation.fork();
    step(&mut simulation, 20);
    step(&mut copy, 20);
    assert_eq!(copy.world().hash().unwrap(), simulation.world().hash().unwrap());
}

/// Regions with a guard and a cape 60 cm behind him.
fn guarded() -> Scene {
    let mut scene = scene(false);
    let region = json!({"format": 2, "entities": [
        {"id": "guard", "position": [0, 1, 0], "size": [1, 1, 1], "color": [1, 1, 1]},
        {"id": "cape", "position": [-0.6, 1, 0], "size": [1, 1, 1], "color": [1, 1, 1],
         "cloth": {}, "worn": {"by": "guard"}}]});
    parse_region(&region.to_string(), "road", &mut scene).unwrap();
    scene
}

fn from_guard_to_cape(world: &World<u32>, region: &str) -> f32 {
    let [guard, cape] =
        ["guard", "cape"].map(|id| world.bodies[&format!("{region}.{id}")].position);
    cape.x - guard.x
}

#[test]
fn a_cape_stays_with_who_wears_it_when_their_region_goes_away() {
    let scene = guarded();
    // He stands with the cape on the other side of the border, and walks on while nobody is there.
    let game = Walk(|world| {
        let tick = world.tick();
        if let Some(guard) = world.bodies.get_mut("1_0.guard") {
            guard.position.x = if tick < 20 { 20.3 } else { 28.0 };
        }
        hero(world).position.x = if (10..20).contains(&tick) { 46.0 } else { 5.0 };
    });
    let mut simulation = Simulation::new(&game, &scene);
    for ticks in [9, 21] {
        step(&mut simulation, ticks);
        let behind = from_guard_to_cape(simulation.world(), "1_0");
        assert!((behind + 0.6).abs() < 0.001, "{behind}");
    }

    // He takes a step in each tick, also in the one in which his region goes away.
    let game = Walk(|world| {
        if let Some(guard) = world.bodies.get_mut("1_0.guard") {
            guard.position.x += 0.01;
        }
        hero(world).position.x = if world.tick() % 20 < 10 { 5.0 } else { 305.0 };
    });
    let mut simulation = Simulation::new(&game, &scene);
    step(&mut simulation, 205);
    let behind = from_guard_to_cape(simulation.world(), "1_0");
    assert!((behind + 0.6).abs() < 0.001, "after ten visits: {behind}");

    // He goes far with the hero.
    let game = Walk(|world| {
        hero(world).position.x = 305.0;
        world.bodies.get_mut("0_0.guard").unwrap().position.x = 306.0;
    });
    let mut simulation = Simulation::new(&game, &scene);
    for _ in 0..3 {
        step(&mut simulation, 1);
        let behind = from_guard_to_cape(simulation.world(), "0_0");
        assert!((behind + 0.6).abs() < 0.001, "{behind}");
    }
}

#[test]
fn who_follows_the_player_out_of_the_map_is_not_lost() {
    let scene = scene(false);
    let game = Walk(|world| {
        let way = if world.tick() < 60 { -1.0 } else { 1.0 };
        hero(world).position.x += way;
        let beside = hero(world).position.x + 1.0;
        world.bodies.get_mut("0_0.dog").unwrap().position.x = beside;
    });
    let mut simulation = Simulation::new(&game, &scene);
    for _ in 0..120 {
        step(&mut simulation, 1);
        let beside = simulation.world().bodies["0_0.dog"].position.x - hero_x(&simulation);
        assert!((beside - 1.0).abs() < 0.001);
    }
    let waits = Walk(|world| hero(world).position.x -= 1.0);
    let mut simulation = Simulation::new(&waits, &scene);
    simulation.correct(0, |world| {
        world.bodies.get_mut("0_0.dog").unwrap().position.x = -8.0;
    });
    step(&mut simulation, 60);
    assert!(!simulation.world().bodies.contains_key("0_0.dog"), "the hero left him behind");
    assert!(simulation.world().body_away("0_0.dog").is_some());
}
