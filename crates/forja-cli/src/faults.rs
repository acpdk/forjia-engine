//! Looks for what goes wrong in the physics of a game while it is played, and says it in words: an
//! agent does not see that a thing trembles, and a picture does not show that it is inside another.

use std::collections::{BTreeMap, BTreeSet};

use forja_core::{Body, LEVEL_ENTERED, Vec3, World};
use forja_schema::Motion;
use serde::Serialize;
use serde_json::{Value, json};

const FAULTS_SHOWN: usize = 50;
/// How deep a thing may be inside another: this part of its smallest side, and these metres at least
/// when it appears and later, when others may press on it.
const PART_INSIDE: f32 = 0.1;
const INSIDE_AT_FIRST: f32 = 0.005;
const INSIDE_LATER: f32 = 0.02;
/// Seconds that a thing has to come out of where it appeared.
const TO_COME_OUT: f32 = 1.0;
/// What trembles goes back and forth more than these metres in these seconds, twice in a row. It
/// does not leave its place by more than the same, nor get to this part of what it went.
const TREMBLES: f32 = 0.05;
const TREMBLES_FOR: f32 = 2.0;
const PART_GONE: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    StartsInside,
    Inside,
    FellOut,
    Trembles,
}

/// The first time that something went wrong with an entity.
#[derive(Serialize)]
struct Fault {
    kind: Kind,
    entity: String,
    tick: u64,
    why: String,
}

/// What was seen of an entity that moves by itself.
struct Seen {
    since: u64,
    place: Vec3,
    path: Path,
    /// Whether it trembled in the seconds before the ones of `path`.
    trembled: bool,
}

/// Where something went in some seconds.
struct Path {
    since: u64,
    from: Vec3,
    /// The metres that it went, there and back, and those that its farthest point turned.
    length: f32,
    turned: Vec3,
    farthest: f32,
}

/// What went wrong in the physics, while a game is played.
pub(crate) struct Faults {
    tick_seconds: f32,
    seen: BTreeMap<String, Seen>,
    told: BTreeSet<(Kind, String)>,
    found: Vec<Fault>,
}

impl Faults {
    pub(crate) fn new(tick_seconds: f32) -> Self {
        Self { tick_seconds, seen: BTreeMap::new(), told: BTreeSet::new(), found: Vec::new() }
    }

    /// Looks at the world before the first tick or after one.
    pub(crate) fn look<S: Serialize>(&mut self, world: &World<S>) {
        // An entity of another level is another one, also with the same name.
        if world.new_events().any(|event| event.kind == LEVEL_ENTERED) {
            self.seen.clear();
        }
        self.seen.retain(|id, _| world.bodies.contains_key(id));
        let tick = world.ticks_played();
        let up = world.gravity().and_then(|gravity| (-gravity).try_normalize());
        let lowest = up.and_then(|up| Some((up, lowest(world, up)?)));
        for (id, body) in &world.bodies {
            let motion = body.physics.as_ref().map(|it| it.motion);
            if !matches!(motion, Some(Motion::Dynamic | Motion::Character)) {
                self.seen.remove(id);
                continue;
            }
            if let Some(why) = lowest.and_then(|lowest| fell_out(body, lowest)) {
                self.tell(Kind::FellOut, id, tick, why);
            }
            if motion == Some(Motion::Dynamic) {
                self.look_at(world, id, body);
            }
        }
    }

    fn look_at<S: Serialize>(&mut self, world: &World<S>, id: &str, body: &Body) {
        let tick = world.ticks_played();
        let seen = self.seen.entry(id.to_string()).or_insert_with(|| Seen {
            since: tick,
            place: body.position,
            path: Path::from(tick, body.position),
            trembled: false,
        });
        let trembles = seen.trembles(tick, body, self.tick_seconds);
        let age = tick.saturating_sub(seen.since);
        if let Some(why) = trembles {
            self.tell(Kind::Trembles, id, tick, why);
        }
        let is_new = age <= 1;
        if !is_new && age as f32 * self.tick_seconds < TO_COME_OUT {
            return;
        }
        let (kind, least) = match is_new {
            true => (Kind::StartsInside, INSIDE_AT_FIRST),
            false => (Kind::Inside, INSIDE_LATER),
        };
        let allowed = (body.size.min_element() * PART_INSIDE).max(least);
        let Some((depth, other)) = world.overlap(id).filter(|(depth, _)| *depth > allowed) else {
            return;
        };
        let depth = depth * 1000.0;
        let why = if is_new {
            format!("it appears {depth:.0} mm inside `{other}`, which throws it out: move it away")
        } else {
            format!(
                "it is {depth:.0} mm inside `{other}`: something heavy presses it, or the rules \
                 move it there"
            )
        };
        self.tell(kind, id, tick, why);
    }

    /// Only the first time: what is wrong is usually so for many ticks.
    fn tell(&mut self, kind: Kind, id: &str, tick: u64, why: String) {
        if self.told.insert((kind, id.to_string())) {
            self.found.push(Fault { kind, entity: id.to_string(), tick, why });
        }
    }

    pub(crate) fn describe(&self) -> Value {
        json!({
            "faults": self.found.iter().take(FAULTS_SHOWN).collect::<Vec<_>>(),
            "faults_total": self.found.len(),
        })
    }

    pub(crate) fn warning(&self) -> Option<String> {
        let first = self.found.first()?;
        Some(format!(
            "the physics have {} fault(s), in `data.physics`; the first is in tick {}, `{}`: {}",
            self.found.len(),
            first.tick,
            first.entity,
            first.why
        ))
    }
}

impl Path {
    fn from(tick: u64, place: Vec3) -> Self {
        Self { since: tick, from: place, length: 0.0, turned: Vec3::ZERO, farthest: 0.0 }
    }
}

impl Seen {
    fn trembles(&mut self, tick: u64, body: &Body, tick_seconds: f32) -> Option<String> {
        let turned = body.spin * tick_seconds * body.size.length() / 2.0;
        let path = &mut self.path;
        path.length += body.position.distance(self.place) + turned.length();
        path.turned += turned;
        path.farthest = path.farthest.max(body.position.distance(path.from));
        self.place = body.position;
        if tick.saturating_sub(path.since) as f32 * tick_seconds < TREMBLES_FOR {
            return None;
        }
        let gone = body.position.distance(path.from) + path.turned.length();
        let trembles =
            path.length > TREMBLES && path.farthest <= TREMBLES && gone < path.length * PART_GONE;
        let length = path.length * 1000.0;
        self.path = Path::from(tick, body.position);
        let trembled = std::mem::replace(&mut self.trembled, trembles);
        (trembles && trembled).then(|| {
            format!(
                "it went {length:.0} mm back and forth in {TREMBLES_FOR} seconds and stays where it \
                 is: give it more room, or a mass closer to that of what it touches"
            )
        })
    }
}

/// How low the lowest thing that holds others is, along `up`.
fn lowest<S>(world: &World<S>, up: Vec3) -> Option<f32> {
    let holds = |body: &&Body| {
        body.physics
            .as_ref()
            .is_some_and(|it| !it.sensor && matches!(it.motion, Motion::Fixed | Motion::Kinematic))
    };
    let heights = world.bodies.values().filter(holds);
    heights.map(|body| body.position.dot(up) - body.size.length() / 2.0).min_by(f32::total_cmp)
}

fn fell_out(body: &Body, (up, lowest): (Vec3, f32)) -> Option<String> {
    let highest_point = body.position.dot(up) + body.size.length() / 2.0;
    (highest_point < lowest && body.velocity.dot(up) < 0.0).then(|| {
        "it falls below everything that could stop it: close the way, or remove it there"
            .to_string()
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use forja_core::{Game, Input, Replay, Status};
    use forja_schema::{Diagnostic, InputLog, Scene, parse_scene};

    /// Runs one rule every tick.
    struct Rule(fn(&mut World<()>));

    impl Game for Rule {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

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

    const NOTHING: fn(&mut World<()>) = |_| {};

    fn thing(id: &str, position: [f32; 3], size: [f32; 3], physics: Value) -> Value {
        json!({"id": id, "position": position, "size": size, "shape": "box", "color": [1, 1, 1],
            "physics": physics})
    }

    fn dynamic(density: f32) -> Value {
        json!({"motion": "dynamic", "density": density})
    }

    /// The faults of 8 seconds on a floor whose top is at a height of 0: kind, entity and tick.
    fn faults(things: Vec<Value>, rule: fn(&mut World<()>)) -> Vec<(Kind, String, u64)> {
        let floor = thing("floor", [0.0, -0.5, 0.0], [20.0, 1.0, 20.0], json!({"motion": "fixed"}));
        faults_in(things.into_iter().chain([floor]).collect(), json!({}), rule)
    }

    fn faults_in(
        entities: Vec<Value>,
        extra: Value,
        rule: fn(&mut World<()>),
    ) -> Vec<(Kind, String, u64)> {
        let mut scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0], "camera":
            {"position": [0, 5, 20], "target": [0, 0, 0],
             "projection": {"kind": "orthographic", "height": 10}},
            "physics": {"space": "3d"}, "entities": entities});
        scene.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let scene = parse_scene(&scene.to_string()).unwrap();
        let inputs = InputLog { format: 1, ticks: 960, players: None, spans: Vec::new() };
        let game = Rule(rule);
        let mut replay = Replay::new(&game, &scene, &inputs);
        let mut faults = Faults::new(Rule::TICK_SECONDS);
        faults.look(replay.world());
        while replay.step() {
            faults.look(replay.world());
        }
        assert_eq!(faults.warning().is_some(), !faults.found.is_empty());
        faults.found.into_iter().map(|it| (it.kind, it.entity, it.tick)).collect()
    }

    #[test]
    fn says_what_appears_inside_another_thing() {
        let one = thing("one", [0.0, 0.5, 0.0], [1.0; 3], dynamic(600.0));
        let two = thing("two", [0.05, 0.75, 0.0], [1.0; 3], dynamic(600.0));
        let found = faults(vec![one, two], NOTHING);
        let expected = ["one", "two"].map(|id| (Kind::StartsInside, id.to_string(), 0));
        assert_eq!(found, expected);
    }

    #[test]
    fn says_what_is_pressed_into_another_thing() {
        let soft = thing("box", [0.0, 0.2, 0.0], [0.4; 3], dynamic(20.0));
        let heavy = thing("block", [0.0, 1.2, 0.0], [1.4; 3], dynamic(22_000.0));
        let found = faults(vec![soft, heavy], NOTHING);
        assert!(
            found.iter().any(|(kind, id, _)| *kind == Kind::Inside && id == "box"),
            "{found:?}"
        );
    }

    #[test]
    fn says_once_what_falls_out_of_the_level() {
        let lost = thing("lost", [11.0, 1.0, 0.0], [1.0; 3], dynamic(600.0));
        let found = faults(vec![lost], NOTHING);
        assert!(matches!(&found[..], [(Kind::FellOut, id, _)] if id == "lost"), "{found:?}");
    }

    #[test]
    fn says_what_trembles_in_its_place() {
        let rule = |world: &mut World<()>| {
            let way = if world.tick() % 20 < 10 { 0.1 } else { -0.1 };
            world.bodies.get_mut("shaken").unwrap().velocity.x = way;
        };
        let shaken = thing("shaken", [0.0, 0.5, 0.0], [1.0; 3], dynamic(600.0));
        let found = faults(vec![shaken], rule);
        // Twice 2 seconds, so that what only settles is not told.
        assert_eq!(found, [(Kind::Trembles, "shaken".to_string(), 480)]);
    }

    #[test]
    fn says_nothing_of_what_moves_and_rests_as_it_should() {
        let rule = |world: &mut World<()>| {
            // It turns without going anywhere.
            let wheel = world.bodies.get_mut("wheel").unwrap();
            (wheel.velocity, wheel.spin) = (Vec3::ZERO, Vec3::Z * 5.0);
            if world.tick() == 1 {
                world.break_apart("jar", None);
            }
        };
        let bricks = (0..20_u8).map(|n| {
            let (column, row) = (f32::from(n % 5), f32::from(n / 5));
            let place = [column * 0.42 + (row % 2.0) * 0.21, 0.1 + row * 0.2, 0.0];
            thing(&format!("brick{n:02}"), place, [0.4, 0.2, 0.2], dynamic(2000.0))
        });
        let mut ball = thing("ball", [5.0, 3.0, 5.0], [0.5; 3], dynamic(500.0));
        ball["shape"] = json!("ball");
        ball["physics"]["bounce"] = json!(0.9);
        let mut wheel = thing("wheel", [-5.0, 2.0, 5.0], [1.0; 3], dynamic(500.0));
        wheel["shape"] = json!("ball");
        let mut jar = thing("jar", [-5.0, 2.0, -5.0], [1.0; 3], dynamic(1000.0));
        jar["breaks"] = json!({"pieces": 20});
        let others = [ball, wheel, jar];
        assert_eq!(faults(bricks.chain(others).collect(), rule), []);
    }

    #[test]
    fn says_nothing_of_what_goes_up_through_a_platform_and_rests_on_tiles() {
        let rule = |world: &mut World<()>| {
            // It takes more than 3 seconds to go through, and then falls on it.
            if world.tick() < 480 {
                world.bodies.get_mut("lifted").unwrap().velocity = Vec3::Y * 0.5;
            }
        };
        let rows = [".......", ".......", "=======", ".......", "#######"];
        let map = json!({"sheet": "rock", "legend": {"#": "wall", "=": "wall"}, "platforms": "=",
            "rows": rows});
        let sheet = json!({"image": "rock.png", "cell": [8, 8],
            "animations": {"wall": {"cells": [0], "ticks": 1}}});
        let extra = json!({"maps": {"m": map}, "sheets": {"rock": sheet}});
        let mut level = thing("level", [0.0; 3], [7.0, 5.0, 4.0], json!({"motion": "fixed"}));
        level["map"] = json!("m");
        let lifted = thing("lifted", [-1.0, -1.0, 0.0], [0.6; 3], dynamic(600.0));
        let resting = thing("resting", [2.0, -1.1, 0.0], [0.8; 3], dynamic(600.0));
        assert_eq!(faults_in(vec![level, lifted, resting], extra, rule), []);
    }
}
