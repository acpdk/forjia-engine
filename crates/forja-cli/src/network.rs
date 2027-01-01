//! Rehearses a game for several players over an invented network.

use std::time::Duration;

use clap::Args;
use forja_core::Game;
use forja_net::Weather;
use forja_net::rehearsal::{Seen, rehearse};
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::save::SavedGame;

/// A picture lasts this long, in seconds: what is played again has to fit in a part of it.
const PICTURE: f64 = 1.0 / 60.0;

#[derive(Args)]
pub(crate) struct NetworkOptions {
    scene: String,
    /// What each player does: a span says whose it is with `player`
    #[arg(long)]
    inputs: String,
    /// Computers that play, each with its player; all that the game can have unless said otherwise
    #[arg(long)]
    players: Option<usize>,
    /// Milliseconds that a packet takes in each way
    #[arg(long, default_value_t = 40, value_parser = clap::value_parser!(u64).range(..=1000))]
    delay: u64,
    /// Most milliseconds that a packet takes besides
    #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u64).range(..=1000))]
    jitter: u64,
    /// Packets lost of every 100
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(..=90))]
    loss: u8,
    /// Another number gives another luck to the packets
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// The entity that a player moves, in the order of the players. What is seen of it is told apart
    #[arg(long)]
    entity: Vec<String>,
}

/// Plays the log with a server and a computer for each player, and tells how each one saw it.
pub(crate) fn network<G: Game>(game: &G, options: &NetworkOptions) -> Result<Envelope, Envelope> {
    let (scene, inputs) = (options.scene.clone(), options.inputs.clone());
    let (levels, inputs) = Files { scene, inputs, from: SavedGame::default() }.read(game)?;
    let players = options.players.unwrap_or(G::PLAYERS);
    if !(1..=G::PLAYERS).contains(&players) {
        let summary = format!("--players must be from 1 to {}", G::PLAYERS);
        return Err(Envelope::bad_input(summary, Value::Null)
            .with_next("`Game::PLAYERS` says how many players the game can have."));
    }
    let weather = Weather {
        delay: Duration::from_millis(options.delay),
        jitter: Duration::from_millis(options.jitter),
        loss: f64::from(options.loss) / 100.0,
        cut: None,
    };
    let owner = |id: &str| options.entity.iter().position(|entity| entity == id);
    let network = (&*vec![weather; players], options.seed);
    let outcome = rehearse(game, levels.levels(), &inputs, network, owner)?;
    let told: Vec<Value> = outcome.players.iter().map(describe::<G>).collect();
    let data = json!({
        "hash": format!("{:016x}", outcome.hash),
        "ticks_per_second": G::TICKS_PER_SECOND,
        "players": told,
    });
    if outcome.players.iter().any(|seen| !seen.is_same) {
        let summary = "Somebody ended in another game than the server";
        return Err(Envelope::check_failed(summary, data)
            .with_next("Run `verify` with the same files: it finds state kept outside `World`."));
    }
    let worst = outcome.players.iter().map(|seen| seen.error[1]).fold(0.0, f32::max);
    let summary = format!(
        "{players} player(s) saw the same game; 95 of every 100 times, things were within {worst:.2} m of \
         their place"
    );
    Ok(Envelope::success(summary, data))
}

fn describe<G: Game>(seen: &Seen) -> Value {
    let shares = |[middle, most, all]: [f32; 3]| json!({"p50": middle, "p95": most, "max": all});
    // Each of these ticks was played between two pictures.
    let longest = PICTURE / (seen.most_replayed.max(1) as f64) * 1000.0;
    json!({
        "error_m": shares(seen.error),
        "own_error_m": shares(seen.own_error),
        "jump_m": shares(seen.jump),
        "ahead_ms": seen.ahead as f64 * f64::from(G::TICK_SECONDS) * 1000.0,
        "late_ticks": seen.late_ticks,
        "stopped_ticks": seen.stopped,
        "corrections": seen.corrections,
        "replayed_ticks": seen.replayed,
        "most_replayed_at_once": seen.most_replayed,
        "tick_must_take_less_than_ms": longest,
        "bytes_per_second": {"sent": seen.bytes_per_second[0], "received": seen.bytes_per_second[1]},
    })
}

#[cfg(test)]
#[allow(clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use forja_core::{Input, Status, Vec3, World};
    use forja_schema::{Diagnostic, Scene};

    use super::*;
    use crate::commands::tests::answer;

    /// Two players who walk.
    struct Walkers;

    impl Game for Walkers {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];
        const AXES: &'static [(&'static str, ())] = &[("x", ())];
        const PLAYERS: usize = 2;

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, input: &Input<Self>) {
            for (number, id) in ["one", "two"].iter().enumerate() {
                let x = input.player(number).map_or(0.0, |player| player.axis(()));
                if let Some(body) = world.bodies.get_mut(*id) {
                    body.position += Vec3::X * x * 0.05;
                }
            }
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn network_tells_how_each_player_saw_the_game() {
        let body = |id: &str| {
            json!({"id": id, "tags": [], "position": [0, 0, 0], "size": [1, 1, 1],
            "color": [1, 1, 1]})
        };
        let scene = json!({"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 1, 1], "target": [0, 0, 0],
                "projection": {"kind": "orthographic", "height": 1}},
            "entities": [body("one"), body("two")]});
        let log = json!({"format": 1, "ticks": 240, "spans": [
            {"from": 60, "to": 120, "axes": {"x": 1.0}},
            {"from": 90, "to": 200, "player": 1, "axes": {"x": -1.0}}]});
        let log = log.to_string();
        let files: &[(&str, &[u8])] = &[("inputs.json", log.as_bytes())];
        let play = |tail: &[&str]| answer(&Walkers, &scene.to_string(), files, tail).json;
        let bad = play(&["network", "--entity", "one", "--entity", "two"]);
        assert_eq!(bad["ok"], true, "{bad}");
        let players = bad["data"]["players"].as_array().unwrap();
        assert_eq!(players.len(), 2);
        for seen in players {
            assert_eq!(
                (&seen["own_error_m"]["p95"], &seen["stopped_ticks"]),
                (&json!(0.0), &json!(0))
            );
            assert!(seen["error_m"]["max"].as_f64().unwrap() > 0.1, "{seen}");
            assert!(seen["ahead_ms"].as_f64().unwrap() > 40.0, "{seen}");
        }
        let verified = play(&["run"]);
        let perfect = play(&["network", "--delay", "5", "--jitter", "0", "--loss", "0"]);
        assert_eq!(perfect["data"]["hash"], verified["data"]["hash"], "{perfect}");
        assert_eq!(play(&["network", "--players", "3"])["ok"], false);
    }
}
