#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
#![allow(clippy::disallowed_types, reason = "one test measures what a tick takes")]
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use forja_core::{Body, Game, Input, Status, Vec3, World};
use forja_schema::{Diagnostic, InputFrame, Scene, parse_scene};
use serde_json::json;

use crate::apart::messages::{FromClient, FromServer, Got};
use crate::apart::{ApartClient, ApartServer};
use crate::held::{Held, runs};
use crate::messages::{read, write};
use crate::{BadPacket, Link, Weather};

pub(super) const TICKS: u32 = 30;
pub(super) const SIGHT: f32 = 40.0;

/// `N` players who walk among boxes that they push. Shooting costs them health, leaves a box there, and removes the
/// post with their number. The state counts the shots.
pub(super) struct Crowd<const N: usize>;

impl<const N: usize> Game for Crowd<N> {
    type State = u32;
    type Action = ();
    type Axis = u8;
    const ACTIONS: &'static [(&'static str, ())] = &[("shoot", ())];
    const AXES: &'static [(&'static str, u8)] = &[("x", 0), ("z", 1)];
    const PLAYERS: usize = N;
    const TICKS_PER_SECOND: u32 = TICKS;
    const SIGHT: Option<f32> = Some(SIGHT);

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) -> u32 {
        0
    }
    fn step(&self, world: &mut World<u32>, input: &Input<Self>) {
        for number in 0..N {
            let Some(player) = input.player(number) else { continue };
            let Some(body) = world.bodies.get_mut(&format!("player_{number}")) else { continue };
            let way = Vec3::new(player.axis(0), 0.0, player.axis(1)).clamp_length_max(1.0) * 5.0;
            let wanted = Vec3::new(way.x, body.velocity.y, way.z);
            body.velocity += (wanted - body.velocity) * 0.25;
            if player.is_held(()) {
                let health = body.number("health").unwrap_or(1_000.0);
                body.set("health", health - 1.0);
                let position = body.position + Vec3::Y * 2.0;
                let shot = Body {
                    size: Vec3::splat(0.2),
                    color: [1.0, 0.0, 0.0],
                    position,
                    ..Body::default()
                };
                world.bodies.insert(format!("shot_{number}_{health}"), shot);
                world.bodies.remove(&format!("post_{number}"));
                world.state += 1;
            }
        }
    }
    fn place_of(&self, world: &World<u32>, player: usize) -> Option<Vec3> {
        Some(world.bodies.get(&format!("player_{player}"))?.position)
    }
    fn status(&self, _: &World<u32>) -> Status {
        Status::Playing
    }
}

struct Dice(u64);

impl Dice {
    /// From -1 to 1.
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963);
        ((self.0 >> 40) as f32 / (1_u64 << 23) as f32) - 1.0
    }
}

pub(super) fn scene(players: usize, side: f32) -> Scene {
    let mut dice = Dice(5);
    let mut entities =
        vec![json!({"id": "ground", "position": [0, -0.5, 0], "size": [side * 2.0, 1, side * 2.0],
        "physics": {"motion": "fixed"}})];
    let mut place = |y: f32| json!([dice.roll() * side / 2.0, y, dice.roll() * side / 2.0]);
    for number in 0..players {
        entities.push(
            json!({"id": format!("player_{number}"), "position": place(0.5), "size": [1, 1, 1],
            "shape": "ball", "physics": {"motion": "dynamic"}}),
        );
        entities.push(
            json!({"id": format!("post_{number}"), "position": place(1.0), "size": [0.3, 2, 0.3],
            "physics": {"motion": "fixed"}}),
        );
        for more in 0..2 {
            entities.push(json!({"id": format!("box_{number}_{more}"), "position": place(0.4),
                "size": [0.8, 0.8, 0.8], "physics": {"motion": "dynamic"}}));
        }
    }
    for entity in &mut entities {
        entity["color"] = json!([1, 1, 1]);
        entity["tags"] = json!([]);
    }
    let scene = json!({"format": 2, "seed": 3, "background": [0, 0, 0], "entities": entities,
        "physics": {"space": "3d", "gravity": [0, -9.81, 0]},
        "camera": {"position": [0, 20, 12], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 50}}});
    parse_scene(&scene.to_string()).unwrap()
}

/// What `player` does in `tick`: they turn about twice each second and shoot now and then, until they rest.
pub(super) fn does(player: usize, tick: u64, rests_at: u64) -> InputFrame {
    if tick >= rests_at {
        return InputFrame::default();
    }
    let turn = (tick + player as u64 * 7) / 17;
    let mut dice = Dice(turn * 1_000 + player as u64);
    dice.roll();
    let axes = [("x".to_string(), dice.roll()), ("z".to_string(), dice.roll())].into();
    let shoots = (tick + player as u64 * 13).is_multiple_of(300);
    InputFrame { actions: shoots.then(|| "shoot".to_string()).into_iter().collect(), axes }
}

pub(super) fn bad_weather() -> Weather {
    let (delay, jitter) = (Duration::from_millis(40), Duration::from_millis(20));
    Weather { delay, jitter, loss: 0.02, cut: None }
}

/// Who plays from another computer.
enum Player<'a, const N: usize> {
    /// When they came, and everything that they saw after each tick.
    Whole(Box<ApartClient<'a, Crowd<N>>>, u64, BTreeMap<u64, BTreeMap<String, Vec3>>),
    /// Who only sends and says what arrived, which costs nothing.
    Mute(Got),
}

/// A server and its players, over invented connections.
struct Field<'a, const N: usize> {
    scene: &'a Scene,
    weather: Weather,
    rests_at: u64,
    server: ApartServer<'a, Crowd<N>>,
    players: BTreeMap<usize, (Player<'a, N>, [Link; 2])>,
    now: Duration,
    /// How far things were seen from where they were: the one of the player, and the others.
    errors: [Vec<f32>; 2],
    /// Things near a player that they did not see, and things far away that they had.
    wrong: [usize; 2],
    /// Milliseconds that each tick and its packets took.
    took: [Vec<f64>; 2],
}

impl<'a, const N: usize> Field<'a, N> {
    fn new(scene: &'a Scene, weather: Weather, rests_at: u64) -> Self {
        let server = ApartServer::new(&Crowd::<N>, scene, Duration::ZERO);
        Self {
            scene,
            weather,
            rests_at,
            server,
            players: BTreeMap::new(),
            now: Duration::ZERO,
            errors: Default::default(),
            wrong: [0; 2],
            took: Default::default(),
        }
    }

    fn come(&mut self, player: usize, is_mute: bool) {
        self.server.join(player, self.now);
        let link = |way| Link::new(self.weather.clone(), player as u64 * 2 + way);
        let who = if is_mute {
            Player::Mute(Got::default())
        } else {
            let client = ApartClient::new(&Crowd::<N>, self.scene, player);
            Player::Whole(Box::new(client), self.server.ticks(), BTreeMap::new())
        };
        self.players.insert(player, (who, [link(0), link(1)]));
    }

    fn play(&mut self, ticks: u64) {
        let end = self.server.ticks() + ticks;
        while self.server.ticks() < end {
            self.now += Duration::from_millis(1);
            let now = self.now;
            for (player, (_, [up, _])) in &mut self.players {
                while let Some(packet) = up.arrived(now) {
                    self.server.receive(*player, &packet, now).unwrap();
                }
            }
            if self.server.next_at() <= now {
                let start = Instant::now();
                self.server.play(now);
                let played = Instant::now();
                let packets = self.server.packets(now);
                self.took[1].push(played.elapsed().as_secs_f64() * 1e3);
                self.took[0].push((played - start).as_secs_f64() * 1e3);
                for (player, packets) in packets {
                    let Some((_, [_, down])) = self.players.get_mut(&player) else { continue };
                    packets.into_iter().for_each(|packet| down.send(now, packet));
                }
                self.compare();
            }
            for (player, (who, [up, down])) in &mut self.players {
                match who {
                    Player::Whole(client, _, shown) => {
                        while let Some(packet) = down.arrived(now) {
                            client.receive(&packet, now).unwrap();
                        }
                        while client.next_at().is_some_and(|at| at <= now) {
                            client.settle();
                            if client.play(&does(*player, client.ticks(), self.rests_at)) {
                                up.send(now, client.packet());
                                shown.insert(
                                    client.ticks(),
                                    client.as_seen(|game| places(game.world())),
                                );
                            }
                        }
                    }
                    Player::Mute(got) => {
                        let mut tick = None;
                        while let Some(packet) = down.arrived(now) {
                            let told: FromServer = read(&packet).unwrap();
                            tick = tick.max(got.take(told.head.number).then_some(told.head.tick));
                        }
                        let Some(first) = tick else { continue };
                        let controls = forja_core::controls_of::<Crowd<N>>();
                        let holds =
                            (first..first + 8).map(|tick| does(*player, tick, self.rests_at));
                        let holds: Vec<_> =
                            holds.map(|frame| Held::of(&frame, &controls)).collect();
                        up.send(
                            now,
                            write(&FromClient {
                                got: *got,
                                first,
                                holds: runs(holds.iter()),
                                is_home: false,
                            }),
                        );
                    }
                }
            }
        }
    }

    /// Compares what each player saw of this tick with what it was.
    fn compare(&mut self) {
        let (world, tick) = (self.server.game().world(), self.server.ticks());
        for (player, (who, _)) in &mut self.players {
            let Player::Whole(_, came_at, shown) = who else { continue };
            let Some(seen) = shown.remove(&tick) else { continue };
            // The first moment is for what is near to arrive.
            if tick < *came_at + u64::from(TICKS) {
                continue;
            }
            let own = format!("player_{player}");
            let here = world.bodies[&own].position;
            for (id, body) in &world.bodies {
                let far = body.position.distance(here);
                match seen.get(id) {
                    Some(it) if !id.starts_with("post") => {
                        self.errors[usize::from(*id != own)].push(it.distance(body.position));
                    }
                    None if far < SIGHT * 0.9 && !id.starts_with("shot") => self.wrong[0] += 1,
                    _ => {}
                }
                let is_far = far > SIGHT * 1.4 && id != "ground";
                self.wrong[1] += usize::from(is_far && seen.contains_key(id));
            }
        }
    }

    fn bytes_per_second(&self, way: usize) -> u64 {
        let bytes: u64 = self.players.values().map(|(_, links)| links[way].bytes).sum();
        bytes * u64::from(TICKS) / self.server.ticks() / self.players.len() as u64
    }

    /// Every player who rests has all that is near as the server has it, and nothing else.
    fn assert_same(&self) {
        let world = self.server.game().world();
        for (player, (who, _)) in &self.players {
            let Player::Whole(client, ..) = who else { continue };
            let (seen, here) =
                (client.game().world(), world.bodies[&format!("player_{player}")].position);
            assert_eq!(seen.state, world.state, "the state of player {player}");
            for (id, body) in &world.bodies {
                let has = seen.bodies.get(id);
                assert!(
                    has.is_some() || body.position.distance(here) > SIGHT,
                    "{player} lacks {id}"
                );
                if let Some(has) = has {
                    let apart = has.position.distance(body.position);
                    assert!(apart < 0.01, "{player} has {id} at {apart} m from its place");
                    assert_eq!(has.values, body.values, "{id} for {player}");
                    assert_eq!((has.size, has.color), (body.size, body.color), "{id} for {player}");
                }
            }
            let strange = seen.bodies.keys().find(|id| !world.bodies.contains_key(*id));
            assert_eq!(strange, None, "{player} has what is no more");
        }
    }
}

pub(super) fn places(world: &World<u32>) -> BTreeMap<String, Vec3> {
    world.bodies.iter().map(|(id, body)| (id.clone(), body.position)).collect()
}

/// What 50, 95 and 100 of every 100 do not pass.
pub(super) fn shares<T: Copy + PartialOrd + Default>(all: &[T]) -> [T; 3] {
    let mut all = all.to_vec();
    all.sort_by(|one, other| one.partial_cmp(other).unwrap());
    let last = all.len().saturating_sub(1);
    [50, 95, 100].map(|share| all.get(last * share / 100).copied().unwrap_or_default())
}

#[test]
fn each_player_has_what_is_near_as_it_is_and_nothing_of_what_is_far() {
    let scene = scene(40, 160.0);
    let mut field = Field::<40>::new(&scene, bad_weather(), 300);
    (0..40).for_each(|player| field.come(player, player >= 8));
    field.play(300);
    assert_eq!(field.wrong, [0, 0], "near and not seen, far and known");
    let [own, others] = field.errors.each_ref().map(|errors| shares(errors));
    assert!(own[1] < 0.05 && own[2] < 0.5, "own {own:?}");
    assert!(others[1] < 0.3 && others[0] < 0.01, "others {others:?}");
    let bytes = [0, 1].map(|way| field.bytes_per_second(way));
    assert!(bytes[0] < 2_000 && bytes[1] < 16_000, "{bytes:?} bytes per second");
    field.play(150);
    field.assert_same();
    assert!(field.server.game().world().state > 20, "nobody shot");
}

#[test]
fn players_come_and_go_while_the_game_goes_on() {
    let scene = scene(4, 50.0);
    let cut = Some((Duration::from_secs(5), Duration::from_secs(7)));
    let mut field = Field::<4>::new(&scene, Weather { cut, ..bad_weather() }, 300);
    field.come(0, false);
    field.play(90);
    field.come(1, false);
    field.play(150);
    field.server.leave(1);
    field.players.remove(&1);
    field.come(2, false);
    field.play(30);
    field.come(1, false);
    field.play(150);
    field.assert_same();
}

#[test]
fn what_a_player_cannot_say_is_refused() {
    let scene = scene(2, 20.0);
    let mut server = ApartServer::new(&Crowd::<2>, &scene, Duration::ZERO);
    let says = |last: u32, actions: &[&str]| {
        let mut got = Got::default();
        got.take(last);
        let actions = actions.iter().map(ToString::to_string).collect();
        let frame = InputFrame { actions, axes: BTreeMap::new() };
        let held = Held::of(&frame, &forja_core::controls_of::<Crowd<2>>());
        write(&FromClient { got, first: 0, holds: vec![(1, held)], is_home: false })
    };
    assert_eq!(server.receive(0, &says(0, &["shoot"]), Duration::ZERO), Err(BadPacket), "not in");
    server.join(0, Duration::ZERO);
    assert_eq!(server.receive(0, &says(0, &["shoot"]), Duration::ZERO), Ok(()));
    assert_eq!(server.receive(0, &says(9, &[]), Duration::ZERO), Err(BadPacket), "never sent");
    assert_eq!(server.receive(7, &says(0, &[]), Duration::ZERO), Err(BadPacket), "nobody");
    assert_eq!(server.receive(0, &[1, 2], Duration::ZERO), Err(BadPacket));
    let mut client = ApartClient::new(&Crowd::<2>, &scene, 0);
    assert_eq!(client.receive(&[1, 2], Duration::ZERO), Err(BadPacket));
    assert!(!client.play(&InputFrame::default()), "nothing was heard yet");
}

/// `cargo test --release -p forja-net --lib how_much -- --ignored --nocapture`
#[test]
#[ignore = "it measures"]
fn how_much_many_players_cost() {
    fn measure<const N: usize>(side: f32) {
        let scene = scene(N, side);
        let mut field = Field::<N>::new(&scene, bad_weather(), u64::MAX);
        (0..N).for_each(|player| field.come(player, player >= 5));
        field.play(300);
        let [play, tell] = field.took.each_ref().map(|took| shares(took));
        let [own, others] = field.errors.each_ref().map(|errors| shares(errors));
        let [up, down] = [0, 1].map(|way| field.bytes_per_second(way));
        println!(
            "{N} players in {side} m: a tick {play:.1?} ms, its packets {tell:.1?} ms, {up} B/s up, {down} down"
        );
        println!("  apart: own {own:.3?} m, others {others:.3?} m, wrong {:?}", field.wrong);
    }
    measure::<200>(280.0);
    measure::<1000>(632.0);
    measure::<1000>(316.0);
}
