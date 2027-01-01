//! Several servers that share a world.

#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]
#![allow(clippy::disallowed_types, reason = "one test measures what a tick takes")]
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use forja_core::{Body, Game, Input, Quat, Status, Vec3, World};
use forja_schema::{Diagnostic, InputFrame, Scene};

use super::tests::{Crowd, SIGHT, TICKS, bad_weather, does, scene, shares};
use crate::apart::messages::{FromClient, FromServer, Got};
use crate::apart::{ApartClient, ApartServer};
use crate::held::{Held, runs};
use crate::messages::{read, write};
use crate::{Link, Weather};

/// Between computers in the same building.
fn near() -> Weather {
    let wait = Duration::from_millis(1);
    Weather { delay: wait, jitter: wait, loss: 0.005, cut: None }
}

/// Who plays, their lines to the servers, and what they saw after each tick.
struct Player<'a, G: Game> {
    client: ApartClient<'a, G>,
    lines: BTreeMap<usize, [Link; 2]>,
    shown: BTreeMap<u64, BTreeMap<String, Vec3>>,
    came_at: u64,
}

/// What is known of one thing of the world, looking at all the servers.
#[derive(Default)]
struct Trace {
    owner: usize,
    place: Vec3,
    velocity: Vec3,
    /// Ticks that it has been in two servers, or in none.
    twice: u64,
    never: u64,
}

struct Mesh<'a, G: Game> {
    rules: &'a G,
    scene: &'a Scene,
    sites: Vec<Vec3>,
    servers: Vec<ApartServer<'a, G>>,
    /// Those that stopped.
    stopped: BTreeSet<usize>,
    between: BTreeMap<(usize, usize), Link>,
    players: BTreeMap<usize, Player<'a, G>>,
    /// Those who only send, and say what arrived.
    mute: BTreeMap<usize, BTreeMap<usize, (Got, [Link; 2])>>,
    now: Duration,
    rests_at: u64,
    traces: BTreeMap<String, Trace>,
    errors: [Vec<f32>; 2],
    /// Things near a player that they did not see.
    unseen: usize,
    /// How far each thing was, when it went to another server, from where it was going.
    jumps: Vec<f32>,
    longest: [u64; 2],
    took: [Vec<f64>; 3],
}

impl<'a, G: Game> Mesh<'a, G> {
    /// Four servers, each with a quarter of a square.
    fn new(rules: &'a G, scene: &'a Scene, side: f32, rests_at: u64, between: Weather) -> Self {
        Self::around(Vec3::ZERO, rules, scene, side, rests_at, between)
    }

    /// The square is around `middle`.
    fn around(
        middle: Vec3,
        rules: &'a G,
        scene: &'a Scene,
        side: f32,
        rests_at: u64,
        between: Weather,
    ) -> Self {
        let at = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]];
        let sites: Vec<Vec3> = at.map(|[x, z]| middle + Vec3::new(x, 0.0, z) * side / 4.0).into();
        let servers = (0..4)
            .map(|own| ApartServer::of_several(rules, scene, Duration::ZERO, sites.clone(), own));
        let pairs = (0..4).flat_map(|from| (0..4).map(move |to| (from, to)));
        let link =
            |(from, to)| ((from, to), Link::new(between.clone(), (from * 4 + to) as u64 + 9_000));
        Self {
            rules,
            scene,
            servers: servers.collect(),
            sites: sites.clone(),
            stopped: BTreeSet::new(),
            between: pairs.map(link).collect(),
            players: BTreeMap::new(),
            mute: BTreeMap::new(),
            now: Duration::ZERO,
            rests_at,
            traces: BTreeMap::new(),
            errors: Default::default(),
            unseen: 0,
            jumps: Vec::new(),
            longest: [0; 2],
            took: Default::default(),
        }
    }

    /// Comes through any server, wherever the player is.
    fn come(&mut self, player: usize) {
        let first = player % 4;
        self.servers[first].join(player, self.now);
        let client =
            ApartClient::of_several(self.rules, self.scene, player, self.sites.clone(), first);
        let came_at = self.servers[0].ticks();
        let lines = [(first, line(player, first))].into();
        self.players.insert(player, Player { client, lines, shown: BTreeMap::new(), came_at });
    }

    fn play(&mut self, ticks: u64) {
        let end = self.servers[0].ticks() + ticks;
        while self.servers[0].ticks() < end {
            self.now += Duration::from_millis(1);
            let now = self.now;
            for (player, it) in &mut self.players {
                for (server, [up, _]) in &mut it.lines {
                    while let Some(packet) = up.arrived(now) {
                        if !self.stopped.contains(server) {
                            self.servers[*server].receive(*player, &packet, now).unwrap();
                        }
                    }
                }
            }
            for (player, lines) in &mut self.mute {
                for (server, (_, [up, _])) in lines {
                    while let Some(packet) = up.arrived(now) {
                        if !self.stopped.contains(server) {
                            self.servers[*server].receive(*player, &packet, now).unwrap();
                        }
                    }
                }
            }
            for ((from, to), link) in &mut self.between {
                while let Some(packet) = link.arrived(now) {
                    self.servers[*to].receive_from(*from, &packet).unwrap();
                }
            }
            if self.servers[0].next_at() <= now {
                for (own, server) in self.servers.iter_mut().enumerate() {
                    if self.stopped.contains(&own) {
                        continue;
                    }
                    let mut at = vec![Instant::now()];
                    while server.next_at() <= now {
                        server.play(now);
                    }
                    at.push(Instant::now());
                    for (to, packets) in server.packets_for_servers() {
                        let link = self.between.get_mut(&(own, to)).unwrap();
                        packets.into_iter().for_each(|packet| link.send(now, packet));
                    }
                    at.push(Instant::now());
                    for (player, packets) in server.packets(now) {
                        let mute = self.mute.get_mut(&player).and_then(|it| it.get_mut(&own));
                        let whole = self.players.get_mut(&player);
                        let whole = whole.and_then(|it| it.lines.get_mut(&own));
                        let Some([_, down]) = whole.or(mute.map(|it| &mut it.1)) else { continue };
                        packets.into_iter().for_each(|packet| down.send(now, packet));
                    }
                    at.push(Instant::now());
                    for (took, pair) in self.took.iter_mut().zip(at.windows(2)) {
                        took.push((pair[1] - pair[0]).as_secs_f64() * 1e3);
                    }
                }
                self.trace();
                self.compare();
                self.play_mute();
            }
            for (player, it) in &mut self.players {
                for (server, [_, down]) in &mut it.lines {
                    while let Some(packet) = down.arrived(now) {
                        it.client.receive_from(*server, &packet, now).unwrap();
                    }
                }
                while it.client.next_at().is_some_and(|at| at <= now) {
                    it.client.settle();
                    it.client.look_for_server(now);
                    let wanted: BTreeSet<usize> = it.client.servers().collect();
                    for server in &wanted {
                        it.lines.entry(*server).or_insert_with(|| {
                            self.servers[*server].watch(*player, now);
                            line(*player, *server)
                        });
                    }
                    it.lines.retain(|server, _| {
                        let is_wanted = wanted.contains(server);
                        if !is_wanted {
                            self.servers[*server].leave(*player);
                        }
                        is_wanted
                    });
                    if it.client.play(&walks(*player, it.client.ticks(), self.rests_at)) {
                        for (server, [up, _]) in &mut it.lines {
                            up.send(now, it.client.packet_for(*server));
                        }
                        let places = it.client.as_seen(|game| places(game.world()));
                        it.shown.insert(it.client.ticks(), places);
                    }
                }
            }
        }
    }

    /// Each one has a line to the servers in sight of where they are.
    fn play_mute(&mut self) {
        let controls = forja_core::controls_of::<G>();
        let zones = self.servers[0].zones.clone();
        for (player, lines) in &mut self.mute {
            let place = self.traces[&format!("player_{player}")].place;
            for server in 0..zones.count() {
                let (far, server_of) = (zones.far(server, place), &mut self.servers[server]);
                if far > SIGHT * 1.5 && lines.remove(&server).is_some() {
                    server_of.leave(*player);
                } else if far < SIGHT * 1.25 && !lines.contains_key(&server) {
                    server_of.watch(*player, self.now);
                    lines.insert(server, (Got::default(), line(*player, server)));
                }
            }
            for (got, [up, down]) in lines.values_mut() {
                let mut tick = None;
                while let Some(packet) = down.arrived(self.now) {
                    let told: FromServer = read(&packet).unwrap();
                    tick = tick.max(got.take(told.head.number).then_some(told.head.tick));
                }
                let Some(first) = tick else { continue };
                let holds = (first..first + 8).map(|tick| walks(*player, tick, self.rests_at));
                let holds: Vec<_> = holds.map(|frame| Held::of(&frame, &controls)).collect();
                let holds = runs(holds.iter());
                up.send(self.now, write(&FromClient { got: *got, first, holds, is_home: false }));
            }
        }
    }

    /// Follows each thing from server to server.
    fn trace(&mut self) {
        let mut owners: BTreeMap<&String, Vec<usize>> = BTreeMap::new();
        let there = self.servers.iter().enumerate().filter(|(it, _)| !self.stopped.contains(it));
        for (own, server) in there {
            for id in server.game().world().bodies.keys().filter(|id| server.decides(id)) {
                owners.entry(id).or_default().push(own);
            }
        }
        for (id, trace) in &mut self.traces {
            trace.never = if owners.contains_key(id) { 0 } else { trace.never + 1 };
            // The rules take the posts away.
            if !id.starts_with("post") {
                self.longest[1] = self.longest[1].max(trace.never);
            }
        }
        for (id, owners) in owners {
            let trace = self.traces.entry(id.clone()).or_default();
            trace.twice = if owners.len() > 1 { trace.twice + 1 } else { 0 };
            // Two may have what is as in the scene.
            if !id.starts_with("post") && id != "ground" {
                self.longest[0] = self.longest[0].max(trace.twice);
            }
            let owner = if owners.contains(&trace.owner) { trace.owner } else { owners[0] };
            let body = &self.servers[owner].game().world().bodies[id];
            if owner != trace.owner && trace.place != Vec3::ZERO {
                let expected = trace.place + trace.velocity * G::TICK_SECONDS;
                self.jumps.push(body.position.distance(expected));
            }
            (trace.owner, trace.place, trace.velocity) = (owner, body.position, body.velocity);
        }
    }

    fn compare(&mut self) {
        let tick = self.servers[0].ticks();
        for (player, it) in &mut self.players {
            let Some(seen) = it.shown.remove(&tick) else { continue };
            if tick < it.came_at + u64::from(TICKS) {
                continue;
            }
            let own = format!("player_{player}");
            let here = self.traces[&own].place;
            for (id, trace) in self.traces.iter().filter(|(_, trace)| trace.never == 0) {
                match seen.get(id) {
                    Some(at) if !id.starts_with("post") => {
                        self.errors[usize::from(*id != own)].push(at.distance(trace.place));
                    }
                    None if trace.place.distance(here) < SIGHT * 0.9
                        && !id.starts_with("shot")
                        && !id.starts_with("post") =>
                    {
                        self.unseen += 1;
                    }
                    _ => {}
                }
            }
        }
    }

    /// How many players each server decides of.
    fn players_of(&self) -> [u32; 4] {
        let mut players = [0; 4];
        let here = self.traces.iter().filter(|(id, _)| id.starts_with("player"));
        here.for_each(|(_, trace)| players[trace.owner] += 1);
        players
    }

    fn bytes_between(&self) -> u64 {
        let bytes: u64 = self.between.values().map(|link| link.bytes).sum();
        bytes * u64::from(TICKS) / self.servers[0].ticks() / 4
    }

    fn report(&self) {
        let changes = self.jumps.len();
        println!("{changes} went to another server, {:.3?} m from their way", shares(&self.jumps));
        println!("ticks in two servers {}, in none {}", self.longest[0], self.longest[1]);
        let [own, others] = self.errors.each_ref().map(|errors| shares(errors));
        println!("own {own:.3?} m, others {others:.3?} m, unseen {}", self.unseen);
        let took = self.took.each_ref().map(|took| shares(took));
        println!(
            "ms: tick {:.1?}, for servers {:.1?}, for clients {:.1?}",
            took[0], took[1], took[2]
        );
        println!("{} B/s from each server to the others", self.bytes_between());
    }

    /// Who rests has all that is near as it is.
    fn assert_same(&self) {
        for (player, it) in &self.players {
            let seen = it.client.game().world();
            let here = self.traces[&format!("player_{player}")].place;
            for (id, trace) in self.traces.iter().filter(|(_, trace)| trace.never == 0) {
                let body = &self.servers[trace.owner].game().world().bodies[id];
                let Some(has) = seen.bodies.get(id) else {
                    assert!(trace.place.distance(here) > SIGHT, "{player} lacks {id}");
                    continue;
                };
                let apart = has.position.distance(body.position);
                assert!(apart < 0.01, "{player} has {id} at {apart} m from its place");
                assert_eq!(has.values, body.values, "{id} for {player}");
            }
            let is_real = |id: &String| self.traces.get(id).is_some_and(|trace| trace.never == 0);
            let strange = seen.bodies.keys().find(|id| !is_real(id));
            assert_eq!(strange, None, "{player} has what is no more");
        }
    }
}

fn places<S>(world: &World<S>) -> BTreeMap<String, Vec3> {
    world.bodies.iter().map(|(id, body)| (id.clone(), body.position)).collect()
}

/// Like [`does`], but on long ways.
fn walks(player: usize, tick: u64, rests_at: u64) -> InputFrame {
    let way = does(player, tick / 90 * 17, rests_at / 90 * 17);
    InputFrame { actions: does(player, tick, rests_at).actions, axes: way.axes }
}

fn line(player: usize, server: usize) -> [Link; 2] {
    let seed = (player * 8 + server * 2) as u64;
    [Link::new(bad_weather(), seed), Link::new(bad_weather(), seed + 1)]
}

/// The rules put each player somewhere, take away who is not there, and who shoots dies and appears again far away.
struct Visitors;

impl Game for Visitors {
    type State = ();
    type Action = ();
    type Axis = u8;
    const ACTIONS: &'static [(&'static str, ())] = &[("shoot", ())];
    const AXES: &'static [(&'static str, u8)] = &[("x", 0), ("z", 1)];
    const PLAYERS: usize = 12;
    const TICKS_PER_SECOND: u32 = TICKS;
    const SIGHT: Option<f32> = Some(SIGHT);

    fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn start(&self, _: &Scene) {}
    fn step(&self, world: &mut World<()>, input: &Input<Self>) {
        for number in 0..Self::PLAYERS {
            let id = format!("player_{number}");
            let Some(player) = input.player(number) else {
                world.bodies.remove(&id);
                continue;
            };
            if player.is_held(()) && world.bodies.contains_key(&id) {
                world.bodies.remove(&id);
                continue;
            }
            let angle = (number as u64 * 5 + world.tick() / 200) as f32;
            let position = Quat::from_rotation_y(angle) * Vec3::X * 90.0;
            let body = world.bodies.entry(id);
            let body = body.or_insert_with(|| Body { position, ..Body::default() });
            let way = Vec3::new(player.axis(0), 0.0, player.axis(1)) * 5.0;
            body.position += way * Self::TICK_SECONDS;
            body.velocity = way;
        }
    }
    fn place_of(&self, world: &World<()>, player: usize) -> Option<Vec3> {
        Some(world.bodies.get(&format!("player_{player}"))?.position)
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

#[test]
fn players_come_die_and_go_wherever_they_are() {
    let scene = scene(0, 200.0);
    let mut mesh = Mesh::new(&Visitors, &scene, 200.0, 700, near());
    for player in 0..12 {
        mesh.come(player);
        mesh.play(10);
    }
    mesh.play(200);
    for player in [3, 7] {
        for server in mesh.players.remove(&player).unwrap().lines.into_keys() {
            mesh.servers[server].leave(player);
        }
    }
    mesh.play(90);
    for gone in ["player_3", "player_7"] {
        assert!(mesh.traces[gone].never > 60, "{gone} is there");
    }
    mesh.come(7);
    mesh.play(360);
    assert!(mesh.longest[0] <= 3, "the same player twice for {} ticks", mesh.longest[0]);
    for player in mesh.players.keys() {
        assert_eq!(mesh.traces[&format!("player_{player}")].never, 0, "{player} is nowhere");
    }
    mesh.assert_same();
}

/// Everybody is in the zone of one server when they come.
#[test]
fn a_crowd_in_one_zone_is_shared_out_and_nobody_notices() {
    let mut scene = scene(64, 60.0);
    // Nobody reaches its end.
    scene.entities[0].size = Vec3::new(600.0, 1.0, 600.0).into();
    let middle = Vec3::new(32.0, 0.0, 32.0);
    let mut mesh = Mesh::around(middle, &Crowd::<64>, &scene, 120.0, 720, near());
    (0..4).for_each(|player| mesh.come(player));
    (4..64).for_each(|player| drop(mesh.mute.insert(player, BTreeMap::new())));
    // They have just come, and everybody is near.
    mesh.play(60);
    (mesh.unseen, mesh.longest) = (0, [0; 2]);
    assert!(mesh.players_of()[0] > 30, "{:?}", mesh.players_of());
    mesh.play(660);
    let shared = mesh.players_of();
    assert!(shared.iter().all(|it| (10..=22).contains(it)), "{shared:?}");
    assert_eq!(mesh.unseen, 0, "near and not seen");
    assert!(mesh.longest[0] <= 8 && mesh.longest[1] == 0, "{:?} ticks", mesh.longest);
    let [own, others] = mesh.errors.each_ref().map(|errors| shares(errors));
    assert!(own[1] < 0.05 && own[2] < 1.0, "own {own:?}");
    assert!(others[1] < 0.3 && others[0] < 0.01, "others {others:?}");
    mesh.play(150);
    mesh.assert_same();
}

#[test]
fn when_a_server_stops_the_others_go_on_with_all_that_it_had() {
    let scene = scene(32, 120.0);
    let mut mesh = Mesh::new(&Crowd::<32>, &scene, 120.0, 420, near());
    (0..32).for_each(|player| mesh.come(player));
    mesh.play(200);
    let had = |it: &(&String, &Trace)| it.1.owner == 1 && it.1.never == 0;
    let had: Vec<_> =
        mesh.traces.iter().filter(had).map(|(id, trace)| (id.clone(), trace.place)).collect();
    assert!(had.iter().filter(|(id, _)| id.starts_with("player")).count() > 3);
    mesh.stopped.insert(1);
    mesh.play(40);
    // The rules take the posts away.
    for (id, place) in had.iter().filter(|(id, _)| !id.starts_with("post")) {
        let trace = &mesh.traces[id];
        assert_eq!(trace.never, 0, "nobody has {id}");
        let most = if id.starts_with("player") { 10.0 } else { 1.0 };
        assert!(
            trace.place.distance(*place) < most,
            "{id} is at {} and was at {place}",
            trace.place
        );
    }
    mesh.play(40);
    mesh.errors = Default::default();
    mesh.unseen = 0;
    mesh.play(260);
    let [own, others] = mesh.errors.each_ref().map(|errors| shares(errors));
    assert!(own[1] < 0.05 && others[1] < 0.3, "own {own:?}, others {others:?}");
    assert_eq!(mesh.unseen, 0, "near and not seen");
    mesh.play(60);
    mesh.assert_same();
}

/// It was only very busy, and then goes on where it was.
#[test]
fn a_server_that_was_taken_for_gone_comes_back_and_nothing_is_twice() {
    let scene = scene(32, 120.0);
    let mut mesh = Mesh::new(&Crowd::<32>, &scene, 120.0, 420, near());
    (0..32).for_each(|player| mesh.come(player));
    mesh.play(200);
    mesh.stopped.insert(1);
    mesh.play(60);
    mesh.stopped.clear();
    mesh.play(60);
    mesh.longest = [0; 2];
    mesh.play(180);
    mesh.report();
    assert!(mesh.longest[0] <= 8 && mesh.longest[1] == 0, "{:?} ticks", mesh.longest);
    assert!(mesh.players_of()[1] > 0, "{:?}", mesh.players_of());
    mesh.play(60);
    mesh.assert_same();
}

/// What is asked of a world of four servers, whatever the lines between them are.
fn assert_one_world(between: Weather) {
    let scene = scene(32, 120.0);
    let mut mesh = Mesh::new(&Crowd::<32>, &scene, 120.0, 360, between);
    (0..32).for_each(|player| mesh.come(player));
    mesh.play(360);
    assert_eq!(mesh.unseen, 0, "near and not seen");
    assert!(mesh.longest[0] <= 8 && mesh.longest[1] == 0, "{:?} ticks", mesh.longest);
    let jumps = shares(&mesh.jumps);
    assert!(mesh.jumps.len() > 10 && jumps[2] < 0.2, "{} jumps {jumps:?}", mesh.jumps.len());
    let [own, others] = mesh.errors.each_ref().map(|errors| shares(errors));
    assert!(own[1] < 0.05 && own[2] < 0.5, "own {own:?}");
    assert!(others[1] < 0.3 && others[0] < 0.01, "others {others:?}");
    assert!(mesh.bytes_between() < 20_000, "{} bytes per second", mesh.bytes_between());
    mesh.play(120);
    mesh.assert_same();
}

#[test]
fn a_world_of_several_servers_is_one_for_who_plays() {
    assert_one_world(near());
}

#[test]
fn a_bad_line_between_servers_loses_nothing() {
    assert_one_world(bad_weather());
}

/// `cargo test --release -p forja-net --lib how_much_several -- --ignored --nocapture`
#[test]
#[ignore = "it measures"]
fn how_much_several_servers_cost() {
    fn measure<const N: usize>(side: f32, middle: f32, ticks: u64) {
        let scene = scene(N, side);
        let middle = Vec3::new(middle, 0.0, middle);
        let mut mesh = Mesh::around(middle, &Crowd::<N>, &scene, side, u64::MAX, near());
        (0..5).for_each(|player| mesh.come(player));
        (5..N).for_each(|player| drop(mesh.mute.insert(player, BTreeMap::new())));
        mesh.play(ticks);
        mesh.took = Default::default();
        mesh.play(120);
        println!("{N} players in {side} m around {middle}, after {ticks} ticks");
        mesh.report();
        println!("{:?} players, {} things", mesh.players_of(), mesh.traces.len());
        let lines: usize = mesh.mute.values().map(BTreeMap::len).sum();
        println!("{:.2} lines for each player", lines as f32 / mesh.mute.len() as f32);
    }
    measure::<1000>(632.0, 0.0, 120);
    measure::<1000>(316.0, 0.0, 120);
    measure::<1000>(316.0, 0.0, 1_500);
    // All of them in the zone of one.
    measure::<1000>(316.0, 200.0, 1_500);
}
