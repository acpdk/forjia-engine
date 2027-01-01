//! What each player sees.
#![allow(clippy::unwrap_used)]

use forja_core::{Game, Replay, Vec3};
use forja_schema::{parse_input_log, parse_scene};
use together::Example;

#[test]
fn each_player_sees_the_game_from_their_place_and_it_goes_on_the_same() {
    let scene = parse_scene(include_str!("../scene.json")).unwrap();
    let controls = forja_core::controls_of::<Example>();
    let inputs = parse_input_log(include_str!("../inputs.json"), &controls).unwrap();
    let mut alone = Replay::new(&Example, &scene, &inputs);
    let mut watched = Replay::new(&Example, &scene, &inputs);
    while alone.step() && watched.step() {
        for player in 0..Example::PLAYERS {
            let (target, ball) = watched.as_seen_by(player, |seen| {
                let ball = seen.world().bodies.get(&format!("player_{player}")).unwrap();
                (Vec3::from(seen.world().camera.target), ball.position)
            });
            assert_eq!(target, ball);
        }
    }
    assert_eq!(watched.world().camera, scene.camera);
    assert_eq!(watched.world().hash().unwrap(), alone.world().hash().unwrap());
}
