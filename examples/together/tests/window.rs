//! A person in a window and a program play together. `scripts/ci.sh` runs it on a virtual screen, with
//! `xdotool` as the person.
#![cfg(target_os = "linux")]
#![allow(clippy::disallowed_methods, clippy::indexing_slicing, clippy::unwrap_used)]

mod common;

use std::process::Command;
use std::thread;
use std::time::Duration;

use common::{INPUTS, SCENE, answer, serve, start_with};

const PROGRAM: &str = env!("CARGO_BIN_EXE_together");

const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/bindings.json");

fn xdotool(arguments: &[&str]) {
    assert!(Command::new("xdotool").args(arguments).status().unwrap().success(), "{arguments:?}");
}

#[test]
#[ignore = "needs a screen and xdotool; scripts/ci.sh runs it"]
fn a_person_in_a_window_plays_with_somebody_far_away() {
    let (_program, output, server) = serve(&["--players", "2", "--ticks", "360"]);
    let [address, fingerprint] = ["address", "fingerprint"].map(|it| server[it].as_str().unwrap());
    let window = [("SDL_VIDEO_DRIVER", "x11"), ("SDL_AUDIO_DRIVER", "dummy")];
    let size = ["--width", "320", "--height", "180"];
    let play = ["play", SCENE, "--bindings", BINDINGS, "--join", address];
    let mut person =
        start_with(&[&play[..], &["--fingerprint", fingerprint], &size[..]].concat(), &window);
    let find = ["search", "--sync", "--onlyvisible", "--name", "^together$"];
    xdotool(&[&find[..], &["windowfocus", "--sync"]].concat());
    // The window is there before the other comes, and the game waits for both.
    xdotool(&["keydown", "d"]);
    let join = ["join", address, SCENE, "--fingerprint", fingerprint, "--inputs", INPUTS];
    let mut other = start_with(&[&join[..], &["--player", "3"]].concat(), &[]);
    thread::sleep(Duration::from_secs(1));
    xdotool(&["keyup", "d"]);

    let served = answer(output);
    for program in [&mut person, &mut other] {
        let seen = answer(program.0.stdout.take().unwrap());
        assert_eq!(seen["data"]["hash"], served["data"]["hash"], "{seen}");
        assert_eq!(seen["data"]["ticks"], 360, "{seen}");
        let shown = seen["data"]["pictures"]["presses"]["count"].as_u64();
        assert!(shown != Some(0), "the key was seen: {seen}");
    }
}
