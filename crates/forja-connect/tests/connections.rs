//! Doors and lines of this same computer, over its real network.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "a real network takes real time"
)]
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use forja_connect::{Door, Event, Identity, Line, MAX_PACKET_BYTES, State};

const PATIENCE: Duration = Duration::from_secs(20);

fn door(places: usize) -> Door {
    let identity = Identity::new(&["localhost", "127.0.0.1"]).unwrap();
    Door::open((Ipv4Addr::LOCALHOST, 0).into(), &identity, places).unwrap()
}

fn line(door: &Door) -> Line {
    Line::to(&door.address().to_string(), Some(door.fingerprint())).unwrap()
}

/// Reads the line until it is no longer coming.
fn settled(line: &mut Line) -> State {
    let start = Instant::now();
    while line.state() == State::Coming && start.elapsed() < PATIENCE {
        assert_eq!(line.arrived(), None);
        std::thread::sleep(Duration::from_millis(1));
    }
    line.state()
}

fn broken(line: &mut Line) -> bool {
    let start = Instant::now();
    while !matches!(line.state(), State::Broken(_)) && start.elapsed() < PATIENCE {
        drop(line.arrived());
        std::thread::sleep(Duration::from_millis(1));
    }
    matches!(line.state(), State::Broken(_))
}

fn came(door: &mut Door) -> forja_connect::Visitor {
    match door.wait(PATIENCE) {
        Some(Event::Came(visitor)) => visitor,
        other => panic!("nobody came: {other:?}"),
    }
}

#[test]
fn packets_go_and_come_whole_and_from_who_sent_them() {
    let mut door = door(2);
    let (mut one, mut two) = (line(&door), line(&door));
    assert_eq!((settled(&mut one), settled(&mut two)), (State::Open, State::Open));
    let (first, second) = (came(&mut door), came(&mut door));
    assert_ne!(first, second);

    let largest = vec![7; MAX_PACKET_BYTES];
    one.send(&largest);
    let Some(Event::Said(who, packet)) = door.wait(PATIENCE) else { panic!("nothing arrived") };
    assert_eq!(packet, largest);
    door.send(who, &largest);
    let start = Instant::now();
    let answer = loop {
        if let Some(packet) = one.arrived() {
            break packet;
        }
        assert!(start.elapsed() < PATIENCE, "no answer: {:?}", one.state());
    };
    assert_eq!(answer, largest);
    assert_eq!(two.arrived(), None);

    // Larger than any network takes: it does not leave, and nothing breaks.
    one.send(&vec![7; MAX_PACKET_BYTES + 1]);
    drop(one);
    assert_eq!(door.wait(PATIENCE), Some(Event::Went(who)));
}

#[test]
fn a_door_that_is_not_the_expected_one_is_not_trusted() {
    let (mine, other) = (door(1), door(1));
    let mut line = Line::to(&mine.address().to_string(), Some(other.fingerprint())).unwrap();
    assert!(matches!(settled(&mut line), State::Broken(_)));
    let mut line = Line::to(&mine.address().to_string(), None).unwrap();
    assert!(matches!(settled(&mut line), State::Broken(_)));
    for wrong in ["", "12", &"g".repeat(64), &"+1".repeat(32), &"ñ".repeat(32)] {
        assert!(Line::to("127.0.0.1:1", Some(wrong)).is_err(), "{wrong} is not a fingerprint");
    }
}

#[test]
fn a_full_door_takes_nobody_until_somebody_leaves() {
    let mut door = door(1);
    let mut one = line(&door);
    assert_eq!(settled(&mut one), State::Open);
    let first = came(&mut door);
    assert!(matches!(settled(&mut line(&door)), State::Broken(_)));

    door.put_out(first);
    assert!(broken(&mut one));
    assert_eq!(door.wait(PATIENCE), Some(Event::Went(first)));
    assert_eq!(settled(&mut line(&door)), State::Open);
}

#[test]
fn who_is_inside_knows_at_once_that_the_door_closed() {
    let mut door = door(1);
    let mut line = line(&door);
    assert_eq!(settled(&mut line), State::Open);
    came(&mut door);
    let start = Instant::now();
    drop(door);
    assert!(broken(&mut line));
    assert!(start.elapsed() < Duration::from_secs(5), "it was only known by the silence");
}

#[test]
#[ignore = "prints numbers for a person"]
fn measure() {
    let mut door = door(1);
    let mut line = line(&door);
    settled(&mut line);
    came(&mut door);
    let mut times: Vec<Duration> = (0..2_000)
        .map(|_| {
            let start = Instant::now();
            line.send(&[1; 200]);
            let Some(Event::Said(who, packet)) = door.wait(PATIENCE) else {
                panic!("nothing arrived")
            };
            door.send(who, &packet);
            while line.arrived().is_none() {
                std::hint::spin_loop();
            }
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "go and come: half {:?}, 99 of 100 {:?}, most {:?}",
        times[1_000], times[1_980], times[1_999]
    );
}

#[test]
fn an_identity_that_was_written_is_the_same_one() {
    let first = Identity::new(&["localhost"]).unwrap();
    let again = Identity::from_text(&first.to_text()).unwrap();
    assert_eq!(first.fingerprint(), again.fingerprint());
    let mut door = Door::open((Ipv4Addr::LOCALHOST, 0).into(), &again, 1).unwrap();
    let line = Line::between_servers(&door.address().to_string(), Some(&first.fingerprint()));
    let mut line = line.unwrap();
    assert_eq!(settled(&mut line), State::Open);
    assert!(matches!(door.wait(PATIENCE), Some(Event::Came(_))));
    for damaged in ["", "00:", "zz:00", "00:00"] {
        assert!(Identity::from_text(damaged).is_err(), "{damaged}");
    }
}
