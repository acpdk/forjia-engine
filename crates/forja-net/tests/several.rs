//! Servers that share a world, and players who come to them, over connections that lose packets.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use forja_core::{Body, Game, Input, Status, Vec3, World};
use forja_net::{Guest, Host, Link, ServerCard, Shared, Weather};
use forja_schema::{Diagnostic, InputFrame, Scene, parse_scene};
use serde_json::json;

const MILLISECOND: Duration = Duration::from_millis(1);

/// Each player appears in a row along a line 300 m long, and walks along it.
struct Walk;

impl Game for Walk {
    type State = ();
    type Action = ();
    type Axis = ();
    const ACTIONS: &'static [(&'static str, ())] = &[];
    const AXES: &'static [(&'static str, ())] = &[("x", ())];
    const PLAYERS: usize = 9;
    const TICKS_PER_SECOND: u32 = 30;
    const SIGHT: Option<f32> = Some(30.0);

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
            let position = Vec3::X * (number as f32 * 30.0 - 120.0);
            let body = world.bodies.entry(id);
            let body = body.or_insert_with(|| Body { position, ..Body::default() });
            body.velocity = Vec3::X * player.axis(()) * 10.0;
            body.position += body.velocity * Self::TICK_SECONDS;
        }
    }
    fn place_of(&self, world: &World<()>, player: usize) -> Option<Vec3> {
        Some(world.bodies.get(&format!("player_{player}"))?.position)
    }
    fn status(&self, _: &World<()>) -> Status {
        Status::Playing
    }
}

fn scene() -> Scene {
    let scene = json!({"format": 2, "seed": 3, "background": [0, 0, 0], "entities": [],
        "camera": {"position": [0, 20, 12], "target": [0, 0, 0],
            "projection": {"kind": "perspective", "fov_degrees": 50}}});
    parse_scene(&scene.to_string()).unwrap()
}

fn shared(own: usize, secret: u8) -> Shared {
    let card = |it: usize| ServerCard {
        address: format!("server-{it}.example:4433"),
        fingerprint: None,
        site: [it as f32 * 100.0 - 100.0, 0.0, 0.0],
    };
    Shared { servers: (0..3).map(card).collect(), own, secret: [secret; 16] }
}

/// Somebody who plays, and which way they walk.
struct Walker<'a> {
    guest: Guest<'a, Walk>,
    /// By the server, with the number of the connection.
    lines: BTreeMap<usize, (u64, [Link; 2])>,
    x: f32,
}

/// Three servers, whose clocks say another time, and those who play.
struct Everything<'a> {
    scene: &'a Scene,
    hosts: Vec<Host<'a, Walk, u64>>,
    between: BTreeMap<(usize, usize), Link>,
    walkers: Vec<Walker<'a>>,
    connections: u64,
    now: Duration,
}

fn bad_weather() -> Weather {
    Weather { delay: MILLISECOND * 20, jitter: MILLISECOND * 10, loss: 0.02, cut: None }
}

/// What the clock of `server` says: the third is also a little fast.
fn clock(server: usize, now: Duration) -> Duration {
    now + Duration::from_millis(1_700) * server as u32 + now / 10_000 * (server as u32 / 2)
}

impl<'a> Everything<'a> {
    fn new(scene: &'a Scene) -> Self {
        let hosts = (0..3).map(|own| Host::of_several(&Walk, scene, shared(own, 7)).unwrap());
        let mut hosts: Vec<_> = hosts.collect();
        let mut between = BTreeMap::new();
        for (from, to) in [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)] {
            hosts[to].came(from as u64, Duration::ZERO);
            between.insert((from, to), Link::new(bad_weather(), (from * 3 + to) as u64));
        }
        let (walkers, now) = (Vec::new(), Duration::ZERO);
        Self { scene, hosts, between, walkers, connections: 10, now }
    }

    fn come(&mut self, x: f32, first: usize) {
        let key = [self.walkers.len() as u8 + 1; 16];
        let guest = Guest::new(&Walk, self.scene, key).unwrap();
        let mut walker = Walker { guest, lines: BTreeMap::new(), x };
        // Until the server says its number, the guest calls it 0.
        self.connections += 1;
        let links = [1, 2].map(|way| Link::new(bad_weather(), self.connections * 4 + way));
        walker.lines.insert(0, (self.connections * 8 + first as u64, links));
        self.hosts[first].came(self.connections * 8 + first as u64, clock(first, self.now));
        self.walkers.push(walker);
    }

    fn play(&mut self, milliseconds: u64) {
        for _ in 0..milliseconds {
            self.now += MILLISECOND;
            for ((from, to), link) in &mut self.between {
                while let Some(packet) = link.arrived(self.now) {
                    let now = clock(*to, self.now);
                    // A word may arrive before the greeting.
                    let _early = self.hosts[*to].receive(*from as u64, &packet, now).ok();
                }
            }
            for (own, host) in self.hosts.iter_mut().enumerate() {
                let now = clock(own, self.now);
                host.keep_pace(now);
                while host.next_at().is_some_and(|due| due <= now) {
                    host.play(now).unwrap();
                }
                for (to, packet) in host.packets_for_servers(now) {
                    self.between.get_mut(&(own, to)).unwrap().send(self.now, packet);
                }
                if self.now.as_millis().is_multiple_of(33) {
                    for (to, packet) in host.packets(now) {
                        let lines = self.walkers.iter_mut().flat_map(|it| it.lines.values_mut());
                        let line = lines.into_iter().find(|(connection, _)| *connection == to);
                        line.into_iter().for_each(|(_, line)| {
                            line[1].send(self.now, packet.clone());
                        });
                    }
                }
            }
            for it in 0..self.walkers.len() {
                self.walk(it);
            }
        }
    }

    fn walk(&mut self, number: usize) {
        let walker = &mut self.walkers[number];
        for (server, (connection, [up, down])) in &mut walker.lines {
            let host = (*connection % 8) as usize;
            while let Some(packet) = up.arrived(self.now) {
                self.hosts[host].receive(*connection, &packet, clock(host, self.now)).unwrap();
            }
            while let Some(packet) = down.arrived(self.now) {
                // What was on its way when the line was given another name is lost.
                let _lost = walker.guest.receive(*server, &packet, self.now).ok();
            }
        }
        if let Some(first) = walker.guest.first()
            && walker.lines.len() == 1
            && let Some((name, line)) = walker.lines.pop_first()
        {
            walker.lines.insert(if line.0 % 8 == first as u64 { first } else { name }, line);
        }
        if let Some(client) = walker.guest.client() {
            client.settle().unwrap();
            while client.next_at().is_some_and(|due| due <= self.now) {
                let axes = [("x".to_string(), walker.x)].into();
                client.play(&InputFrame { axes, ..InputFrame::default() });
            }
        }
        if walker.guest.first().is_some() {
            let wanted: BTreeSet<usize> =
                walker.guest.servers().into_iter().map(|(server, _)| server).collect();
            let old: Vec<usize> =
                walker.lines.keys().copied().filter(|it| !wanted.contains(it)).collect();
            for server in old {
                let (connection, _) = walker.lines.remove(&server).unwrap();
                self.hosts[server].went(connection, clock(server, self.now));
            }
            for server in wanted {
                if let std::collections::btree_map::Entry::Vacant(line) = walker.lines.entry(server)
                {
                    self.connections += 1;
                    let connection = self.connections * 8 + server as u64;
                    let links = [1, 2].map(|way| Link::new(bad_weather(), connection * 4 + way));
                    line.insert((connection, links));
                    walker.guest.reconnected(server);
                    self.hosts[server].came(connection, clock(server, self.now));
                }
            }
        }
        if self.now.as_millis().is_multiple_of(33) {
            for (server, packet) in walker.guest.packets(self.now) {
                walker.lines.get_mut(&server).unwrap().1[0].send(self.now, packet);
            }
        }
    }

    /// The servers that say that `player` is somewhere in their zone, and where.
    fn places(&self, player: usize) -> Vec<(usize, f32)> {
        let place = |own: usize| {
            let world = self.hosts[own].server()?.game().world();
            let x = Walk.place_of(world, player)?.x;
            let site = |it: usize| (it as f32 * 100.0 - 100.0 - x).abs();
            (0..3).all(|other| site(own) <= site(other)).then_some((own, x))
        };
        (0..3).filter_map(place).collect()
    }

    fn player(&mut self, walker: usize) -> usize {
        self.walkers[walker].guest.client().unwrap().player()
    }

    fn assert_together(&mut self) {
        let ticks: Vec<u64> =
            self.hosts.iter().map(|host| host.server().unwrap().ticks()).collect();
        assert!(ticks.iter().max().unwrap() - ticks.iter().min().unwrap() <= 1, "{ticks:?}");
        let players: BTreeSet<usize> = (0..self.walkers.len()).map(|it| self.player(it)).collect();
        assert_eq!(players.len(), self.walkers.len(), "two with one place");
        for walker in 0..self.walkers.len() {
            let player = self.player(walker);
            let places = self.places(player);
            let [(_, x)] = places[..] else { panic!("player {player} is in {places:?}") };
            let client = self.walkers[walker].guest.client().unwrap();
            let seen = Walk.place_of(client.sure(), player).unwrap().x;
            assert!((seen - x).abs() < 3.0, "player {player} is at {x} and sees {seen}");
        }
    }
}

#[test]
fn servers_find_each_other_and_let_players_go_from_one_to_another() {
    let scene = scene();
    let mut all = Everything::new(&scene);
    all.play(3_000);
    for (first, x) in [(0, 0.5), (0, 0.0), (1, -1.0), (2, -1.0), (2, 0.0)] {
        all.come(x, first);
        all.play(300);
    }
    all.play(3_000);
    all.assert_together();
    let before: Vec<usize> = (0..5)
        .map(|it| {
            let player = all.player(it);
            all.places(player)[0].0
        })
        .collect();
    all.play(12_000);
    all.assert_together();
    let after: Vec<usize> = (0..5)
        .map(|it| {
            let player = all.player(it);
            all.places(player)[0].0
        })
        .collect();
    assert_ne!(before, after, "nobody went to another server");
}

#[test]
fn who_loses_every_line_comes_back_to_the_same_place_through_any_server() {
    let scene = scene();
    let mut all = Everything::new(&scene);
    all.play(2_000);
    all.come(0.3, 0);
    all.play(3_000);
    let player = all.player(0);
    // The program ends and starts again with the same key, through another server.
    let old = all.walkers.pop().unwrap();
    for (server, (connection, _)) in old.lines {
        all.hosts[server].went(connection, clock(server, all.now));
    }
    all.play(1_000);
    all.come(0.3, 2);
    all.play(3_000);
    all.assert_together();
    assert_eq!(all.player(0), player);
}

#[test]
fn who_does_not_know_the_secret_is_no_server() {
    let scene = scene();
    let [mut one, mut other] = [(0, 7), (1, 8)]
        .map(|(own, secret)| Host::of_several(&Walk, &scene, shared(own, secret)).unwrap());
    one.came(1_u64, Duration::ZERO);
    for (to, packet) in other.packets_for_servers(Duration::ZERO) {
        assert!(to != 0 || one.receive(1, &packet, Duration::ZERO).is_err());
    }
}
