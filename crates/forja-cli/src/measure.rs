//! How long pictures take on this computer. No rule sees them.

use std::time::Duration;

use forja_core::{Game, Replay, World};
use forja_render::{Frame, RenderError, Renderer};
use serde_json::{Map, Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::levels::LevelFiles;
use crate::report::{frame_of, render_failure};
use crate::times::{Clock, Spread, milliseconds};

/// Pictures that are drawn before measuring, while the driver prepares its shaders.
const WARM_UP: u32 = 5;

/// A thing that a scene may do without, its name, and how to leave it out.
type Part = (&'static str, fn(&mut Frame));

const PARTS: [Part; 20] = [
    ("sun shadows", |frame| frame.sun.shadows = false),
    ("lamp shadows", |frame| frame.lamps.iter_mut().for_each(|it| it.lamp.shadows = false)),
    ("flat shadows", |frame| {
        frame.lamps.iter_mut().for_each(|it| it.lamp.flat_shadows = false);
    }),
    ("lamps", |frame| frame.lamps.clear()),
    ("auto exposure", |frame| {
        if let Some(look) = &mut frame.look {
            look.auto_exposure = None;
        }
    }),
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

/// Plays the whole log as fast as possible and draws the pictures that a screen would show, each of
/// them once. So it also finds those that take long only the first time, or in one moment of the game.
pub(crate) fn measure_play<G: Game>(
    game: &G,
    files: &Files,
    size: (u32, u32),
) -> Result<Envelope, Envelope> {
    let (levels, inputs) = files.read(game)?;
    let mut replay = files.from.replay(game, &levels, &inputs)?;
    let mut renderer = Renderer::new().map_err(render_failure)?;
    let (mut draw, mut rules) = (Spread::default(), Spread::default());
    let (mut late, mut worst) = (0_u64, (Duration::ZERO, 0));
    let limit = Duration::from_secs(1).checked_div(G::PICTURES_PER_SECOND).unwrap_or_default();
    let first = replay.world().ticks_played();
    let mut level = None;
    for picture in 0_u64.. {
        let ticks = picture.saturating_mul(G::TICKS_PER_SECOND.into());
        let tick =
            first.saturating_add(ticks.checked_div(G::PICTURES_PER_SECOND.into()).unwrap_or(0));
        if !play_until(&mut replay, tick, &mut rules) {
            break;
        }
        let now = replay.world().level().map(str::to_string);
        if level.as_ref() != Some(&now) {
            load::<G>(&mut renderer, &levels, replay.world())?;
            level = Some(now);
        }
        let start = Clock::start();
        let frame = frame_of::<G>(replay.world());
        renderer.draw(&frame, size.0, size.1).map_err(render_failure)?;
        let time = start.now();
        draw.note(time);
        late = late.saturating_add(u64::from(time > limit));
        worst = worst.max((time, replay.world().ticks_played()));
    }
    let data = json!({
        "adapter": renderer.adapter_name(), "tick": replay.world().ticks_played(),
        "width": size.0, "height": size.1, "pictures": draw.count(),
        "draw_ms": draw.describe(), "rules_ms": rules.describe(),
        "late": late, "worst": { "tick": worst.1, "ms": milliseconds(worst.0) },
    });
    let summary = format!(
        "{late} of {} pictures take longer than {:.2} ms",
        draw.count(),
        limit.as_secs_f64() * 1000.0
    );
    Ok(Envelope::success(summary, data))
}

/// Returns false when the game or the log ends before `tick`.
fn play_until<G: Game>(replay: &mut Replay<'_, G>, tick: u64, rules: &mut Spread) -> bool {
    while replay.world().ticks_played() < tick {
        let start = Clock::start();
        if !replay.step() {
            return false;
        }
        rules.note(start.now());
    }
    true
}

fn load<G: Game>(
    renderer: &mut Renderer,
    levels: &LevelFiles,
    world: &World<G::State>,
) -> Result<(), Envelope> {
    let art = levels.load_art(world.level(), world.look.as_ref())?;
    renderer.load(&art).map_err(render_failure)
}

/// Draws the same picture `pictures` times, whole and without each of its parts.
pub(crate) fn measure<G: Game>(
    game: &G,
    files: &Files,
    tick: u64,
    size: (u32, u32),
    pictures: u32,
) -> Result<Envelope, Envelope> {
    let (levels, inputs) = files.read(game)?;
    #[allow(unused_mut)]
    let mut replay = files.from.replay_until(game, &levels, &inputs, tick)?;
    let mut renderer = Renderer::new().map_err(render_failure)?;
    load::<G>(&mut renderer, &levels, replay.world())?;
    let frame = frame_of::<G>(replay.world());
    if let Ok(pan) = std::env::var("FORJA_PAN") {
        return pan_of::<G>(&renderer, replay, size, &pan);
    }
    let time =
        |frame: &Frame| time_of(&renderer, frame, size, pictures, true).map_err(render_failure);
    let (middle, slowest) = time(&frame)?;
    let (still, _) = time_of(&renderer, &frame, size, pictures, false).map_err(render_failure)?;
    let on_card = |moves| stages_of(&renderer, &frame, size, pictures, moves);
    let (moved, kept) =
        (on_card(true).map_err(render_failure)?, on_card(false).map_err(render_failure)?);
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
        "milliseconds_on_card": moved,
        "milliseconds_on_card_nothing_moved": kept,
        "milliseconds_without": without,
    });
    let summary = format!("A picture takes {:.2} ms", middle.as_secs_f64() * 1000.0);
    Ok(Envelope::success(summary, data))
}

/// EXPERIMENT: `FORJA_PAN=pictures,degrees,x,y,z,every,folder` turns and moves the camera in each picture
/// and plays a tick. It saves one of `every` from the 8th on, and times those that it does not save.
/// With `FORJA_BEST` each saved picture is drawn alone, with all the samples.
fn pan_of<G: Game>(
    renderer: &Renderer,
    mut replay: Replay<'_, G>,
    size: (u32, u32),
    pan: &str,
) -> Result<Envelope, Envelope> {
    let parts: Vec<&str> = pan.split(',').collect();
    let number = |at: usize| parts.get(at).and_then(|it| it.parse::<f32>().ok()).unwrap_or(0.0);
    let (pictures, degrees, every) = (number(0) as u32, number(1), number(5) as u32);
    let folder = std::path::PathBuf::from(parts.get(6).copied().unwrap_or("."));
    let is_best = std::env::var_os("FORJA_BEST").is_some();
    let mut stages: Vec<(&'static str, Vec<Duration>)> = vec![("all", Vec::new())];
    for picture in 0..pictures {
        let mut frame = frame_of::<G>(replay.world());
        let turn = (degrees * picture as f32).to_radians();
        let (from, to) = (frame.camera.position, frame.camera.target);
        let [x, y, z] = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let (sine, cosine) = turn.sin_cos();
        let to = [x * cosine + z * sine, y, z * cosine - x * sine];
        let count = picture as f32;
        let from = [
            from[0] + number(2) * count,
            from[1] + number(3) * count,
            from[2] + number(4) * count,
        ];
        frame.camera.position = from;
        frame.camera.target = [from[0] + to[0], from[1] + to[1], from[2] + to[2]];
        let is_saved = picture >= 8 && every > 0 && picture % every == 0;
        if is_saved || is_best {
            if is_saved {
                let image = if is_best {
                    renderer.render(&frame, size.0, size.1)
                } else {
                    renderer.render_next(&frame, size.0, size.1)
                };
                let path = folder.join(format!("{picture:03}.png"));
                crate::files::write_png(&path, &image.map_err(render_failure)?)?;
            }
        } else if let Some(times) =
            renderer.draw_in_stages(&frame, size.0, size.1).map_err(render_failure)?
            && picture >= 8
        {
            let all = ("all", times.iter().map(|(_, time)| *time).sum());
            for (name, time) in std::iter::once(all).chain(times) {
                match stages.iter_mut().find(|(other, _)| *other == name) {
                    Some((_, times)) => times.push(time),
                    None => stages.push((name, vec![time])),
                }
            }
        }
        if std::env::var_os("FORJA_FREEZE").is_none() {
            replay.step();
        }
    }
    let middle: Map<String, Value> = stages
        .into_iter()
        .map(|(name, times)| (name.to_owned(), json!(milliseconds(middle_of(times)))))
        .collect();
    Ok(Envelope::success("pan".to_owned(), json!(middle)))
}

/// Middle time of the graphics card with each part of a picture and with all of it, in the order in which
/// it draws them. Null if the card cannot say it.
fn stages_of(
    renderer: &Renderer,
    frame: &Frame,
    size: (u32, u32),
    pictures: u32,
    everything_moves: bool,
) -> Result<Value, RenderError> {
    warm_up(renderer, frame, size)?;
    let mut parts: Vec<(&'static str, Vec<Duration>)> = vec![("all", Vec::new())];
    for _ in 0..pictures {
        if everything_moves {
            renderer.forget();
        }
        let Some(times) = renderer.draw_in_stages(frame, size.0, size.1)? else {
            return Ok(Value::Null);
        };
        let all = ("all", times.iter().map(|(_, time)| *time).sum());
        for (name, time) in std::iter::once(all).chain(times) {
            match parts.iter_mut().find(|(other, _)| *other == name) {
                Some((_, times)) => times.push(time),
                None => parts.push((name, vec![time])),
            }
        }
    }
    let middle = parts
        .into_iter()
        .map(|(name, times)| json!({ "part": name, "ms": milliseconds(middle_of(times)) }));
    Ok(middle.collect())
}

fn warm_up(renderer: &Renderer, frame: &Frame, size: (u32, u32)) -> Result<(), RenderError> {
    (0..WARM_UP).try_for_each(|_| renderer.draw(frame, size.0, size.1))
}

fn middle_of(mut times: Vec<Duration>) -> Duration {
    times.sort_unstable();
    times.get(times.len() / 2).copied().unwrap_or_default()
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
    warm_up(renderer, frame, size)?;
    let mut times = Vec::new();
    for _ in 0..pictures {
        if everything_moves {
            renderer.forget();
        }
        let start = Clock::start();
        renderer.draw(frame, size.0, size.1)?;
        times.push(start.now());
    }
    let longest = times.iter().max().copied().unwrap_or_default();
    Ok((middle_of(times), longest))
}
