//! A server in real time: from a press until the video that shows it is ready to be sent.
//!
//! `ordinary`: the input is read when the pretended screen turns, the picture is shown in the next turn and
//! only then compressed, as when a finished game is captured. `late`: the same, but the picture begins as late as is
//! safe, as `play` of the engine does. `direct`: there is no screen, each picture is compressed once drawn.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use forja_core::{Input, Simulation};
use forja_render::Renderer;
use forja_schema::{InputFrame, parse_scene};
use serde_json::json;

use crate::game::Walk;

/// What the encoder of a graphics card is pretended to take, conversion included.
const ENCODING: Duration = Duration::from_millis(5);
const MARGIN: Duration = Duration::from_millis(4);

fn wait_until(time: Instant) {
    let left = time.saturating_duration_since(Instant::now());
    std::thread::sleep(left.saturating_sub(Duration::from_micros(300)));
    while Instant::now() < time {
        std::hint::spin_loop();
    }
}

pub fn serve(mode: &str, fps: u32, seconds: u32, (width, height): (u32, u32), load: u32, encoder: &str) {
    let mut scene = parse_scene(&json!({"format": 1, "seed": 1, "background": [0.4, 0.6, 0.8],
        "camera": {"position": [0, 2, 8], "target": [0, 1, 0], "projection": {"kind": "perspective", "fov_degrees": 60}},
        "entities": (0..60).map(|it| json!({"id": format!("box-{it}"), "size": [0.8, 0.8, 0.8],
            "position": [it % 10 * 2 - 9, 0.5, -(it / 10) * 2], "color": [0.8, 0.1 * f64::from(it % 10), 0.2]}))
            .collect::<Vec<_>>()}).to_string()).unwrap();
    let mut renderer = Renderer::new().unwrap();
    renderer.load(&forja_cli::experiment_art("-", &scene)).unwrap();
    let mut play = Simulation::new(&Walk, &scene);
    let kbps = if fps > 60 { "20000" } else { "15000" };
    let mut child = Command::new(encoder)
        .args(["-", "-", &width.to_string(), &height.to_string(), &fps.to_string(), kbps])
        .args(["ultrafast", "-", "0", "-", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let (mut to, mut from) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
    // At most one picture waits for the encoder.
    let (sender, receiver) = mpsc::sync_channel::<(Vec<u8>, Vec<Instant>, Instant)>(1);
    let compress = std::thread::spawn(move || {
        let (mut waits, mut encoding) = (Vec::new(), Vec::new());
        for (rgba, presses, shown) in receiver {
            to.write_all(&to_yuv(&rgba, width as usize, height as usize)).unwrap();
            to.flush().unwrap();
            let mut length = [0; 4];
            from.read_exact(&mut length).unwrap();
            wait_until(shown + ENCODING);
            let ready = Instant::now();
            encoding.push(ready - shown);
            waits.extend(presses.into_iter().map(|press| ready - press));
        }
        (waits, encoding)
    });
    // Warm up.
    for _ in 0..30 {
        play.step(&Input::from(&InputFrame::default()));
        renderer.render_next(&forja_cli::experiment_frame::<Walk>(play.world()), width, height).unwrap();
    }
    let turn = Duration::from_secs(1) / fps;
    let begin = Instant::now() + turn;
    let mut presses = (0_u64..).scan(0x9E37_79B9_7F4A_7C15_u64, |seed, index| {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        Some(begin + Duration::from_micros(index * 43_000 + *seed % 43_000))
    }).peekable();
    let (mut drawing, mut late, mut slowest) = (Vec::new(), 0, Duration::ZERO);
    let mut next = 0;
    let pictures = fps * seconds;
    for _ in 0..pictures {
        let shown = begin + turn * (next + 1);
        if mode == "late" {
            wait_until((shown - (slowest + MARGIN).min(turn)).max(begin + turn * next));
        } else {
            wait_until(begin + turn * next);
        }
        let start = Instant::now();
        let mut new = Vec::new();
        while presses.peek().is_some_and(|press| *press <= start) {
            new.extend(presses.next());
        }
        for _ in 0..120 / fps {
            play.step(&Input::from(&InputFrame::default()));
        }
        let image = renderer.render_next(&forja_cli::experiment_frame::<Walk>(play.world()), width, height).unwrap();
        drawing.push(start.elapsed());
        wait_until(start + Duration::from_millis(load.into()));
        let took = start.elapsed();
        // Forgets a slow picture little by little.
        slowest = took.max(slowest.mul_f64(0.995));
        let now = Instant::now();
        // The turn of the screen that shows it.
        let mut turns = next + 1;
        while begin + turn * turns < now {
            turns += 1;
        }
        late += turns - next - 1;
        next = turns;
        if mode != "direct" {
            wait_until(begin + turn * turns);
        }
        sender.send((image.rgba, new, Instant::now())).unwrap();
    }
    drop(sender);
    let (waits, encoding) = compress.join().unwrap();
    child.wait().unwrap();
    let spread = |mut times: Vec<Duration>| {
        times.sort();
        let at = |share: usize| (times[times.len() * share / 100].as_secs_f64() * 1e4).round() / 10.0;
        let mean = times.iter().sum::<Duration>().as_secs_f64() * 1e3 / times.len() as f64;
        json!({"mean": (mean * 10.0).round() / 10.0, "middle": at(50), "95%": at(95), "count": times.len()})
    };
    println!("{}", json!({"mode": mode, "fps": fps, "pretended_draw_ms": load, "press_to_video_ms": spread(waits),
        "real_draw_ms": spread(drawing), "convert_and_encode_ms": spread(encoding), "late": late}));
}

/// As the encoder reads it. A graphics card does this by itself.
fn to_yuv(rgba: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut all: Vec<u8> = rgba.chunks_exact(4)
        .map(|it| ((66 * i32::from(it[0]) + 129 * i32::from(it[1]) + 25 * i32::from(it[2]) + 4224) >> 8) as u8).collect();
    let color = |r: i32, g: i32, b: i32| {
        (0..height / 2).flat_map(move |y| (0..width / 2).map(move |x| {
            let at = (y * 2 * width + x * 2) * 4;
            let [red, green, blue] = [0, 1, 2].map(|it| i32::from(rgba[at + it]));
            ((r * red + g * green + b * blue + 32896) >> 8) as u8
        })).collect::<Vec<_>>()
    };
    all.extend(color(-38, -74, 112));
    all.extend(color(112, -94, -18));
    all
}
