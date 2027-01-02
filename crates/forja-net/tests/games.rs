//! Whole games over invented networks.
#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing, clippy::unwrap_used)]

mod common;

use std::time::Duration;

use common::{PLAYERS, SECOND, Shots, Shove, busy_players, owner, scene};
use forja_core::Replay;
use forja_net::Weather;
use forja_net::rehearsal::{Outcome, rehearse};
use forja_schema::InputLog;

fn weather(delay: u64, jitter: u64, loss: f64) -> Weather {
    let [delay, jitter] = [delay, jitter].map(Duration::from_millis);
    Weather { delay, jitter, loss, cut: None }
}

fn play(weather: &[Weather], seconds: u64) -> Outcome {
    let played = rehearse(&Shove, &scene(12), &busy_players(seconds), (weather, 5), owner);
    played.unwrap()
}

fn alone(log: &InputLog) -> (u64, Shots) {
    let scene = scene(12);
    let mut replay = Replay::new(&Shove, &scene, log);
    replay.run_until(u64::MAX);
    (replay.world().hash().unwrap(), replay.world().state.clone())
}

#[test]
fn over_a_good_network_the_game_is_the_one_of_a_single_computer() {
    let outcome = play(&vec![weather(5, 0, 0.0); PLAYERS], 6);
    assert_eq!(outcome.hash, alone(&busy_players(6)).0);
    for seen in outcome.players {
        assert!(seen.is_same && seen.stopped == 0, "{seen:?}");
        assert!(seen.own_error[1] < 0.005, "{seen:?}");
    }
}

#[test]
fn over_a_bad_network_everybody_ends_in_the_same_game_and_it_costs_little() {
    let bad = vec![weather(40, 20, 0.05); PLAYERS];
    let outcome = play(&bad, 6);
    assert_eq!(play(&bad, 6), outcome, "a rehearsal repeats");
    for seen in outcome.players {
        assert!(seen.is_same && seen.stopped == 0, "{seen:?}");
        assert!(seen.most_replayed <= 20 && seen.late_ticks < 30, "{seen:?}");
        assert!(seen.error[1] < 0.3 && seen.own_error[1] < 0.05, "{seen:?}");
        // What was wrong is not put right at once.
        assert!(seen.jump[2] < seen.error[2] / 4.0, "{seen:?}");
        assert!(seen.bytes_per_second.iter().all(|bytes| *bytes < 12_000), "{seen:?}");
    }
}

#[test]
fn one_player_with_a_terrible_connection_does_not_slow_down_the_others() {
    let good = weather(10, 2, 0.0);
    let mut all = vec![good; PLAYERS];
    let fine = play(&all, 8);
    all[2] = weather(150, 100, 0.2);
    all[2].cut = Some((Duration::from_secs(3), Duration::from_secs(5)));
    let outcome = play(&all, 8);
    let [first, _, third, _] = &outcome.players[..] else { panic!("four players") };
    assert!(third.is_same && third.stopped > SECOND, "it waits and comes back: {third:?}");
    assert!(first.is_same && first.stopped == 0, "{first:?}");
    assert_eq!(
        (first.ahead, first.late_ticks),
        (fine.players[0].ahead, fine.players[0].late_ticks)
    );
    assert!(first.own_error[1] < 0.005, "{first:?}");
}

#[test]
#[ignore = "prints numbers for a person"]
fn measure() {
    for (name, all) in [
        ("lan", weather(1, 1, 0.0)),
        ("city", weather(10, 5, 0.001)),
        ("good", weather(25, 10, 0.005)),
        ("country", weather(40, 20, 0.02)),
        ("bad", weather(75, 40, 0.05)),
    ] {
        println!("{name}");
        for seen in play(&vec![all; PLAYERS], 20).players {
            println!("   {seen:?}");
        }
    }
}
