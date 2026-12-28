//! Choosing with the mouse in a real window. `scripts/ci.sh` runs it on a virtual screen, with
//! `xdotool` as the player. SDL allows one test in each program.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::process::Command;
use std::thread;
use std::time::Duration;

use forja_platform::{Platform, Pointed, WindowBox, WindowOptions};

/// Does something with the mouse in the window `choices`, and says what it pointed at.
fn pointed_after(platform: &mut Platform, arguments: &[&str]) -> Pointed {
    let window = ["search", "--sync", "--onlyvisible", "--name", "^choices$"];
    let done = Command::new("xdotool").args(window).args(arguments).status().unwrap();
    assert!(done.success(), "{arguments:?}");
    thread::sleep(Duration::from_millis(100));
    platform.poll();
    platform.take_pointed()
}

#[test]
#[ignore = "needs a screen and xdotool; scripts/ci.sh runs it"]
fn the_mouse_of_a_captured_window_chooses_while_there_are_choices() {
    let mut platform = Platform::new().unwrap();
    let options = WindowOptions {
        title: "choices".to_string(),
        size: (200, 100),
        fullscreen: false,
        capture_mouse: true,
        close_on_escape: false,
    };
    platform.open_window(&options).unwrap();
    platform.show_window().unwrap();
    pointed_after(&mut platform, &["windowfocus", "--sync"]);
    let click = ["click", "1"];
    assert_eq!(pointed_after(&mut platform, &click), Pointed::default());

    // From 50 to 100 pixels across, and from 40 to 60 down.
    let choice = WindowBox { from: [0.25, 0.4], to: [0.5, 0.6] };
    platform.use_choices(vec![choice]);
    let mut move_to = |x, y| pointed_after(&mut platform, &["mousemove", "--window", "%1", x, y]);
    assert_eq!([move_to("10", "10"), move_to("48", "50")], [Pointed::default(); 2]);
    assert_eq!(move_to("52", "50"), Pointed { at: Some(0), is_chosen: false });
    let chosen = Pointed { at: Some(0), is_chosen: true };
    assert_eq!(pointed_after(&mut platform, &click), chosen);

    platform.use_choices(Vec::new());
    assert_eq!(pointed_after(&mut platform, &click), Pointed::default());
}
