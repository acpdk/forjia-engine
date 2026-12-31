//! A server and a client that hear each other when the test says so.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::{SECOND, Shove, scene};
use forja_net::{Client, Server};
use forja_schema::InputFrame;

/// A server and a client joined by calls, without delay.
fn pair(scene: &forja_schema::Scene) -> (Server<'_, Shove>, Client<'_, Shove>) {
    let mut server = Server::new(&Shove, scene, Duration::ZERO);
    server.join(0, Duration::ZERO);
    (server, Client::new(&Shove, scene, 0))
}

fn shoot(is_held: bool) -> InputFrame {
    let actions = is_held.then(|| "shoot".to_string()).into_iter().collect();
    InputFrame { actions, axes: Default::default() }
}

#[test]
fn a_press_that_arrives_late_counts_once() {
    let scene = scene(0);
    let (mut server, mut client) = pair(&scene);
    server.play(Duration::ZERO).unwrap();
    client.receive(&server.packet_for(0).unwrap(), Duration::ZERO).unwrap();
    client.settle().unwrap();
    let mut packets = Vec::new();
    for tick in 1..10 {
        // Only tick 3 has the press.
        assert!(client.play(&shoot(tick == 3)));
        packets.push(client.packet());
    }
    let now = server.next_at();
    (0..6).for_each(|_| server.play(now).unwrap());
    let shots = |server: &Server<Shove>| server.game().world().state.count[0];
    assert_eq!(shots(&server), 0);
    for packet in &packets {
        server.receive(0, packet, now).unwrap();
    }
    (0..5).for_each(|_| server.play(now).unwrap());
    assert_eq!(shots(&server), 1);
    client.receive(&server.packet_for(0).unwrap(), now).unwrap();
    let settled = client.settle().unwrap();
    assert!(settled.own_was_late);
    assert_eq!(client.game().world().state.count[0], 1);
}

#[test]
fn a_player_who_goes_silent_leaves_and_comes_back_without_starting_again() {
    let scene = scene(0);
    let (mut server, mut client) = pair(&scene);
    let is_there = |server: &Server<Shove>| server.game().world().state.present[0];
    let mut run = |seconds: u64, hears: bool| {
        for _ in 0..seconds * SECOND {
            let now = server.next_at();
            server.play(now).unwrap();
            let packet = server.packet_for(0).unwrap();
            if hears {
                client.receive(&packet, now).unwrap();
                client.settle().unwrap();
                client.play(&shoot(false));
                server.receive(0, &client.packet(), now).unwrap();
            }
        }
        (is_there(&server), server.ticks() - client.sure_ticks(), client.differs_since())
    };
    assert_eq!(run(2, true), (true, 0, None));
    assert!(run(4, false).0);
    assert!(!run(2, false).0);
    assert_eq!(run(2, true), (true, 0, None));
    // Longer than the server remembers.
    let now = (0..31 * SECOND).fold(Duration::ZERO, |_, _| {
        let now = server.next_at();
        server.play(now).unwrap();
        now
    });
    assert!(server.packet_for(0).is_none());
    server.receive(0, &client.packet(), now).unwrap();
    assert!(server.packet_for(0).is_none());
}

#[test]
fn nobody_changes_what_they_did_nor_plays_in_the_future() {
    let scene = scene(0);
    let (mut server, mut client) = pair(&scene);
    let (_, mut other) = pair(&scene);
    let hello = server.packet_for(0).unwrap();
    for (client, shoots) in [(&mut client, false), (&mut other, true)] {
        client.receive(&hello, Duration::ZERO).unwrap();
        // As far ahead as it can go.
        while client.play(&shoot(shoots)) {}
        server.receive(0, &client.packet(), Duration::ZERO).unwrap();
    }
    for _ in 0..30 {
        server.play(server.next_at()).unwrap();
    }
    assert_eq!(server.game().world().state.count[0], 0, "the first that arrives counts");
    assert_eq!(server.late_ticks(0), 0);
}

#[test]
fn no_packet_stops_the_server_or_a_client() {
    let scene = scene(0);
    let (mut server, mut client) = pair(&scene);
    for _ in 0..20 {
        let now = server.next_at();
        server.play(now).unwrap();
        client.receive(&server.packet_for(0).unwrap(), now).unwrap();
        client.settle().unwrap();
        client.play(&shoot(true));
        server.receive(0, &client.packet(), now).unwrap();
    }
    let packets = [client.packet(), server.packet_for(0).unwrap()];
    let mut dice = 1_u32;
    let mut roll = || {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (dice >> 8) as usize
    };
    for _ in 0..20_000 {
        let mut packet = packets[roll() % 2].clone();
        for _ in 0..=roll() % 4 {
            let place = roll() % packet.len();
            packet[place] = roll() as u8;
        }
        packet.truncate(1 + roll() % (packet.len() * 2));
        let now = server.next_at();
        server.receive(0, &packet, now).unwrap_or(());
        client.receive(&packet, now).unwrap_or(());
    }
    assert_eq!(server.receive(1, &packets[0], Duration::ZERO), Err(forja_net::BadPacket));
    assert_eq!(server.receive(99, &packets[0], Duration::ZERO), Err(forja_net::BadPacket));
    server.play(server.next_at()).unwrap();
    client.settle().unwrap();
}

#[test]
fn a_client_with_another_game_finds_it_out() {
    let (one, other) = (scene(0), scene(1));
    let (mut server, _) = pair(&one);
    let (_, mut client) = pair(&other);
    for _ in 0..=SECOND {
        let now = server.next_at();
        server.play(now).unwrap();
        client.receive(&server.packet_for(0).unwrap(), now).unwrap();
        client.settle().unwrap();
    }
    assert_eq!(client.differs_since(), Some(SECOND));
}
