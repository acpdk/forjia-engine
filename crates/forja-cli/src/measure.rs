//! How long pictures take on this computer. It reads the clock, and no rule sees it.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::time::{Duration, Instant};

use forja_core::Game;
use forja_render::{Frame, RenderError, Renderer};
use serde_json::{Map, Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::report::{frame_of, render_failure};

/// Pictures that are drawn before measuring, while the driver prepares its shaders.
const WARM_UP: u32 = 5;

/// A thing that a scene may do without, its name, and how to leave it out.
type Part = (&'static str, fn(&mut Frame));

const PARTS: [Part; 18] = [
    ("sun shadows", |frame| frame.sun.shadows = false),
    ("lamp shadows", |frame| frame.lamps.iter_mut().for_each(|it| it.lamp.shadows = false)),
    ("lamps", |frame| frame.lamps.clear()),
    ("many lamps", |frame| {
        if let Some(look) = &mut frame.look {
            look.many_lamps = false;
        }
    }),
    ("rooms", |frame| frame.rooms.clear()),
    ("contact shade", |frame| {
        if let Some(look) = &mut frame.look {
            look.contact_shade = false;
        }
    }),
    ("bounced light", |frame| {
        if let Some(look) = &mut frame.look {
            look.bounced_light = false;
        }
    }),
    ("skip hidden", |frame| {
        if let Some(look) = &mut frame.look {
            look.skip_hidden = false;
        }
    }),
    ("mirrors", |frame| {
        if let Some(look) = &mut frame.look {
            look.mirrors = false;
        }
    }),
    ("look", |frame| frame.look = None),
    ("texts", |frame| {
        frame.texts.clear();
        frame.labels.clear();
    }),
    ("effects", |frame| frame.effects.clear()),
    ("smoke", |frame| frame.smokes.clear()),
    ("water", |frame| frame.waters.clear()),
    ("models", |frame| frame.models.clear()),
    ("pieces", |frame| frame.pieces.clear()),
    ("cloth", |frame| frame.cloths.clear()),
    ("hair", |frame| frame.hairs.clear()),
];

/// Draws the same picture `pictures` times, whole and without each of its parts.
pub(crate) fn measure<G: Game>(
    game: &G,
    files: &Files,
    tick: u64,
    size: (u32, u32),
    pictures: u32,
) -> Result<Envelope, Envelope> {
    let (levels, inputs) = files.read(game)?;
    let replay = files.from.replay_until(game, &levels, &inputs, tick)?;
    let art = levels.load_art(replay.world().level())?;
    let mut renderer = Renderer::new().map_err(render_failure)?;
    renderer.load(&art).map_err(render_failure)?;
    let frame = frame_of::<G>(replay.world());
    let time =
        |frame: &Frame| time_of(&renderer, frame, size, pictures, true).map_err(render_failure);
    let (middle, slowest) = time(&frame)?;
    let (still, _) = time_of(&renderer, &frame, size, pictures, false).map_err(render_failure)?;
    let mut without = Map::new();
    for (name, leave_out) in PARTS {
        let mut less = frame.clone();
        leave_out(&mut less);
        without.insert(name.to_owned(), milliseconds(time(&less)?.0));
    }
    let data = json!({
        "adapter": renderer.adapter_name(), "tick": replay.world().ticks_played(),
        "width": size.0, "height": size.1, "pictures": pictures,
        "milliseconds": {
            "middle": milliseconds(middle), "slowest": milliseconds(slowest),
            "nothing_moved": milliseconds(still),
        },
        "milliseconds_without": without,
    });
    let summary = format!("A picture takes {:.2} ms", middle.as_secs_f64() * 1000.0);
    Ok(Envelope::success(summary, data))
}

/// Middle and longest time of a picture, from asking for it until the graphics card ends.
/// Shadows and reflections of things that do not move are kept, so `everything_moves` tells the longest it can take.
fn time_of(
    renderer: &Renderer,
    frame: &Frame,
    size: (u32, u32),
    pictures: u32,
    everything_moves: bool,
) -> Result<(Duration, Duration), RenderError> {
    for _ in 0..WARM_UP {
        renderer.draw(frame, size.0, size.1)?;
    }
    let mut times = Vec::new();
    for _ in 0..pictures {
        if everything_moves {
            renderer.forget();
        }
        let start = Instant::now();
        renderer.draw(frame, size.0, size.1)?;
        times.push(start.elapsed());
    }
    times.sort_unstable();
    let middle = times.get(times.len() / 2).copied().unwrap_or_default();
    Ok((middle, times.last().copied().unwrap_or_default()))
}

/// With two decimals.
fn milliseconds(time: Duration) -> Value {
    json!((time.as_secs_f64() * 100_000.0).round() / 100.0)
}
