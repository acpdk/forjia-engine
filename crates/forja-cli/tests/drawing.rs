//! Drawing in a real window. `scripts/ci.sh` runs it on a virtual screen.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use forja_platform::{Platform, WindowOptions};
use forja_render::{Frame, WindowRenderer};
use forja_schema::{Camera, Projection};

const SIZE: (u32, u32) = (64, 64);

#[test]
#[ignore = "needs a screen; scripts/ci.sh runs it"]
fn drawing_goes_on_after_the_window_is_given_again() {
    let mut platform = Platform::new().unwrap();
    let options = WindowOptions {
        title: "drawing".to_string(),
        size: SIZE,
        fullscreen: false,
        capture_mouse: false,
        hide_mouse: false,
        close_on_escape: false,
    };
    let window = platform.open_window(&options).unwrap();
    assert_eq!(platform.surface().unwrap(), window);
    let mut renderer = pollster::block_on(WindowRenderer::open(window.clone(), false)).unwrap();
    let projection = Projection::Orthographic { height: 1.0 };
    let camera = Camera { position: [0.0, 0.0, 1.0], target: [0.0; 3], projection };
    let frame = Frame::new(camera, [0.5; 3]);
    for _ in 0..3 {
        assert!(renderer.show(&frame, &[], SIZE).unwrap());
        renderer.move_to(window.clone());
    }
}
