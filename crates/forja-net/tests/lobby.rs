//! Players who come to a host, over connections that lose packets.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod common;

use std::collections::BTreeMap;
use std::time::Duration;

use common::{PLAYERS, SECOND, Shove, busy_players, scene};
use forja_net::{Guest, Host, Refusal};
use forja_schema::{InputLog, Scene};

/// A host and its guests, joined by calls that lose one packet of every `loses`.
struct Room<'a> {
    host: Host<'a, Shove, u32>,
    guests: BTreeMap<u32, Guest<'a, Shove>>,
    log: InputLog,
    now: Duration,
    packets: u64,
    loses: u64,
}

impl<'a> Room<'a> {
    fn new(scene: &'a Scene, players: usize, loses: u64) -> Self {
        let host = Host::new(&Shove, scene, players).unwrap();
        let (guests, now) = (BTreeMap::new(), Duration::ZERO);
        Self { host, guests, log: busy_players(4), now, packets: 0, loses }
    }

    fn come(&mut self, visitor: u32, guest: Guest<'a, Shove>) {
        self.host.came(visitor, self.now);
        self.guests.insert(visitor, guest);
    }

    fn arrives(&mut self) -> bool {
        self.packets += 1;
        !self.packets.is_multiple_of(self.loses)
    }

    fn wait(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.now += Duration::from_secs(1) / SECOND as u32;
            for visitor in self.guests.keys().copied().collect::<Vec<_>>() {
                let guest = self.guests.get_mut(&visitor).unwrap();
                if let Some(client) = guest.client() {
                    client.settle().unwrap();
                    while client.next_at().is_some_and(|due| due <= self.now) {
                        client.play(&self.log.of_player(client.player(), client.ticks()));
                    }
                }
                if let Some((_, packet)) = guest.packets(self.now).pop()
                    && self.arrives()
                {
                    self.host.receive(visitor, &packet, self.now).unwrap();
                }
            }
            while self.host.next_at().is_some_and(|due| due <= self.now) {
                self.host.play(self.now).unwrap();
            }
            for (visitor, packet) in self.host.packets(self.now) {
                if self.arrives()
                    && let Some(guest) = self.guests.get_mut(&visitor)
                {
                    guest.receive(0, &packet, self.now).unwrap();
                }
            }
        }
    }

    fn leave(&mut self, visitor: u32) -> Guest<'a, Shove> {
        self.host.went(visitor, self.now);
        self.guests.remove(&visitor).unwrap()
    }

    fn refusal(&mut self, scene: &'a Scene, key: u8) -> Option<Refusal> {
        self.come(99, Guest::new(&Shove, scene, [key; 16]).unwrap());
        self.wait(SECOND / 2);
        self.leave(99).refusal()
    }
}

#[test]
fn the_game_begins_when_all_are_in_and_everybody_knows_how_it_ended() {
    let scene = scene(4);
    let mut room = Room::new(&scene, PLAYERS, 5);
    for visitor in 0..PLAYERS as u32 {
        assert!(room.host.server().is_none());
        room.come(visitor, Guest::new(&Shove, &scene, [visitor as u8; 16]).unwrap());
        room.wait(SECOND);
    }
    room.wait(4 * SECOND);
    assert!(!room.host.everybody_knows());
    room.host.end();
    let ticks = room.host.server().unwrap().ticks();
    room.wait(SECOND);
    assert!(room.host.everybody_knows());
    let hash = room.host.server().unwrap().game().world().hash().unwrap();
    for guest in room.guests.values_mut() {
        assert!(guest.is_over());
        let client = guest.client().unwrap();
        assert_eq!((client.sure_ticks(), client.differs_since()), (ticks, None));
        assert_eq!(client.sure().hash().unwrap(), hash);
    }
}

#[test]
fn who_loses_the_connection_gets_the_same_place_back_and_nobody_else_does() {
    let scene = scene(0);
    let mut room = Room::new(&scene, 2, 7);
    for visitor in 0..2 {
        room.come(visitor, Guest::new(&Shove, &scene, [visitor as u8; 16]).unwrap());
    }
    room.wait(2 * SECOND);
    let mut guest = room.leave(1);
    assert_eq!(room.host.present().collect::<Vec<_>>(), [0]);
    // Somebody else gets another place.
    room.come(2, Guest::new(&Shove, &scene, [2; 16]).unwrap());
    room.wait(SECOND);
    assert_eq!(room.guests.get_mut(&2).unwrap().client().unwrap().player(), 2);

    guest.reconnected(0);
    room.come(3, guest);
    room.wait(SECOND);
    assert_eq!(room.host.present().collect::<Vec<_>>(), [0, 1, 2]);
    let server = room.host.server().unwrap().ticks();
    let client = room.guests.get_mut(&3).unwrap().client().unwrap();
    assert_eq!((client.player(), client.differs_since()), (1, None));
    assert!(server - client.sure_ticks() < 10);
}

#[test]
fn who_cannot_play_is_told_why() {
    let (scene, other) = (scene(0), common::scene(1));
    let mut room = Room::new(&scene, 2, 7);
    assert_eq!(room.refusal(&other, 9), Some(Refusal::AnotherGame));
    // Who left before the beginning keeps no place.
    assert_eq!(room.refusal(&scene, 8), None);
    for visitor in 0..PLAYERS as u32 {
        assert_eq!(room.host.present().count(), visitor as usize);
        room.come(visitor, Guest::new(&Shove, &scene, [visitor as u8; 16]).unwrap());
        room.wait(SECOND / 4);
    }
    assert_eq!(room.refusal(&scene, 9), Some(Refusal::Full));
    // A game that is over takes nobody.
    room.leave(1);
    room.wait(31 * SECOND);
    room.host.end();
    assert_eq!(room.refusal(&scene, 1), Some(Refusal::TooLate));
}

#[test]
fn who_has_been_away_for_long_leaves_their_place_to_who_comes() {
    let scene = scene(0);
    let mut room = Room::new(&scene, 1, 7);
    let guest = |key: u32| Guest::new(&Shove, &scene, [key as u8; 16]).unwrap();
    (0..PLAYERS as u32).for_each(|visitor| room.come(visitor, guest(visitor)));
    room.wait(SECOND);
    let place = room.guests.get_mut(&2).unwrap().client().unwrap().player();
    room.leave(2);
    room.wait(20 * SECOND);
    room.leave(3);
    assert_eq!(room.refusal(&scene, 9), Some(Refusal::Full));
    room.wait(11 * SECOND);
    room.come(5, guest(5));
    room.wait(2 * SECOND);
    let client = room.guests.get_mut(&5).unwrap().client().unwrap();
    assert_eq!((client.player(), client.differs_since()), (place, None));
    assert_eq!(room.refusal(&scene, 9), Some(Refusal::Full), "the other one may still come back");
}

#[test]
fn who_comes_late_or_was_away_for_long_enters_the_game_as_it_is() {
    let scene = scene(12);
    let mut room = Room::new(&scene, 2, 5);
    room.log = busy_players(60);
    let guest = |key: u8| Guest::new(&Shove, &scene, [key; 16]).unwrap();
    (0..2).for_each(|visitor| room.come(visitor, guest(visitor as u8)));
    room.wait(3 * SECOND);
    let mut away = room.leave(1);
    room.wait(32 * SECOND);
    room.come(2, guest(2));
    room.wait(SECOND / 4);
    away.reconnected(0);
    room.come(3, away);
    room.wait(2 * SECOND);
    // Another copy, when everybody has one before.
    room.wait(6 * SECOND);
    room.come(4, guest(4));
    room.wait(3 * SECOND);
    room.host.end();
    room.wait(SECOND / 2);
    let server = room.host.server().unwrap();
    let hash = server.game().world().hash().unwrap();
    let players = room.guests.values_mut().map(|guest| {
        let client = guest.client().unwrap();
        assert_eq!((client.sure_ticks(), client.differs_since()), (server.ticks(), None));
        assert_eq!(client.sure().hash().unwrap(), hash);
        client.player()
    });
    assert_eq!(players.collect::<Vec<_>>(), [0, 2, 1, 3]);
}

#[test]
fn who_says_nothing_or_nonsense_is_not_let_in() {
    let scene = scene(0);
    let mut host = Host::new(&Shove, &scene, 1).unwrap();
    let mut guest = Guest::new(&Shove, &scene, [0; 16]).unwrap();
    let hello = guest.packets(Duration::ZERO).pop().unwrap().1;
    host.came(1, Duration::ZERO);
    for length in 0..hello.len() {
        assert!(host.receive(1, &hello[..length], Duration::ZERO).is_err());
    }
    // A packet of the game from who has no place.
    assert!(host.receive(1, &[1, 3, 0, 0, 0], Duration::ZERO).is_err());
    assert!(host.server().is_none());
    assert_eq!(host.overstayed(Duration::from_secs(5)).count(), 0);
    assert_eq!(host.overstayed(Duration::from_secs(6)).collect::<Vec<_>>(), [1]);
    let mut other = hello.clone();
    other[1] ^= 2;
    host.receive(1, &other, Duration::ZERO).unwrap();
    let (_, no) = host.packets(Duration::ZERO).remove(0);
    guest.receive(0, &no, Duration::ZERO).unwrap();
    assert_eq!(guest.refusal(), Some(Refusal::AnotherEngine));
}
