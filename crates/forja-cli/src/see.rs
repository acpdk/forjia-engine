use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::Args;
use forja_core::{Body, Game, World};
use forja_eyes::{Level, Moment, Thing, Walk, line_up, see_change};
use forja_judge::triangles_of;
use forja_render::{Art, Frame, Renderer};
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::files::{check_output_path, write_png, write_text};
use crate::report::{frame_of, number_of, render_failure};
use crate::save::SavedGame;

/// Ticks between two looks at what moves.
const STEP: u64 = 6;

#[derive(Args)]
pub(crate) struct SeeOptions {
    #[command(flatten)]
    files: Files,
    /// The moment to look at. What moves is followed from here to the end of the log
    #[arg(long, default_value_t = 1)]
    tick: u64,
    /// The scene before a change: only what the change broke is told, in a few lines
    #[arg(long)]
    before: Option<String>,
    /// File to write with the text, ending in .txt; without it the text is in the answer
    #[arg(long)]
    text: Option<PathBuf>,
    /// Picture to write, ending in .png, with the things of each kind side by side. A second one ends
    /// in `-2.png`, and so on
    #[arg(long)]
    lineup: Option<PathBuf>,
    /// Picture to write, ending in .png, with what breaks a rule beside something that does not
    #[arg(long)]
    marked: Option<PathBuf>,
}

/// Tells an agent what rules a level follows and what breaks them.
pub(crate) fn see<G: Game>(game: &G, options: &SeeOptions) -> Result<Envelope, Envelope> {
    let SeeOptions { files, tick, before, text, lineup, marked } = options;
    for (path, extension) in [(text, "txt"), (lineup, "png"), (marked, "png")] {
        path.as_ref().map_or(Ok(()), |it| check_output_path(it, extension))?;
    }
    let seconds = G::TICK_SECONDS;
    let (Look { things, frame, art, .. }, alarm, seen) = match before {
        None => {
            let look = look(game, files, *tick)?;
            let seen = forja_eyes::see(&look.things, &look.walks, seconds);
            (look, None, seen)
        }
        Some(before) => {
            let old = Files {
                scene: before.clone(),
                inputs: files.inputs.clone(),
                from: SavedGame::default(),
            };
            let old = look(game, &old, *tick)?;
            // The old level is looked at while the new one is read.
            let (seen, now) = std::thread::scope(|scope| {
                let seen = scope.spawn(|| forja_eyes::see(&old.things, &old.walks, seconds));
                let now = look(game, files, *tick);
                (seen.join(), now)
            });
            let seen = seen.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            let old = Level { things: old.things, walks: old.walks, seen };
            let Look { things, walks, frame, art } = now?;
            let (new, alarm) = see_change(&old, things, walks, seconds);
            (Look { things: new.things, walks: new.walks, frame, art }, Some(alarm), new.seen)
        }
    };

    let mut pictures = Vec::new();
    if lineup.is_some() || marked.is_some() {
        let ids: BTreeMap<u64, usize> =
            things.iter().enumerate().map(|(index, it)| (number_of(&it.id), index)).collect();
        let mut renderer = Renderer::new().map_err(render_failure)?;
        renderer.load(&art).map_err(render_failure)?;
        for (out, only_marked) in [(lineup, false), (marked, true)] {
            let Some(out) = out else { continue };
            for (index, page) in
                line_up(&frame, &ids, &things, &seen, only_marked).iter().enumerate()
            {
                let path = match index {
                    0 => out.clone(),
                    _ => out.with_extension(format!("{}.png", index.saturating_add(1))),
                };
                let mut image = renderer
                    .render(&page.frame, page.size.0, page.size.1)
                    .map_err(render_failure)?;
                page.sign(&mut image);
                write_png(&path, &image)?;
                pictures.push(path.display().to_string());
            }
        }
    }
    let (summary, told) = match alarm {
        Some(alarm) => (
            format!("The change made {} things break a rule of the level", alarm.broken.len()),
            alarm.text,
        ),
        None => (
            format!("{} of {} things break a rule of the level", seen.breaks.len(), things.len()),
            seen.text,
        ),
    };
    let shown = match text {
        Some(path) => {
            write_text(path, &told)?;
            Value::Null
        }
        None => Value::from(told),
    };
    Ok(Envelope::success(summary, json!({ "text": shown, "pictures": pictures })))
}

/// A level at a moment and how it moves from there.
struct Look {
    things: Vec<Thing>,
    walks: Vec<Walk>,
    frame: Frame,
    art: Art,
}

pub(crate) fn level_of<G: Game>(
    game: &G,
    scene: &str,
    inputs: &str,
) -> Result<(Vec<Thing>, Vec<Walk>), Envelope> {
    let files = Files { scene: scene.into(), inputs: inputs.into(), from: SavedGame::default() };
    look(game, &files, 1).map(|it| (it.things, it.walks))
}

fn look<G: Game>(game: &G, files: &Files, tick: u64) -> Result<Look, Envelope> {
    let (levels, inputs) = files.read(game)?;
    let mut replay = files.from.replay_until(game, &levels, &inputs, tick)?;
    let world = replay.world();
    let art = levels.load_art(world.level(), world.look.as_ref())?;
    let frame = frame_of::<G>(world);
    let mut things = things_of(world, &frame, &art);
    let start: BTreeMap<String, Body> = world.bodies.clone();

    let mut walks: BTreeMap<String, Walk> = BTreeMap::new();
    loop {
        let world = replay.world();
        for (id, body) in &world.bodies {
            let walk = walks
                .entry(id.clone())
                .or_insert_with(|| Walk { id: id.clone(), moments: Vec::new() });
            walk.moments.push(Moment {
                tick: world.tick(),
                place: body.position,
                turn: body.rotation,
            });
        }
        let goes_on = (0..STEP).fold(true, |goes_on, _| goes_on && replay.step());
        if !goes_on {
            break;
        }
    }
    walks.retain(|id, walk| {
        let from = start.get(id).map(|it| it.position);
        walk.moments.iter().any(|it| from.is_none_or(|from| it.place.distance(from) > 0.001))
    });
    for thing in &mut things {
        thing.moves = walks.contains_key(&thing.id);
    }
    let walks: Vec<Walk> = walks.into_values().collect();
    Ok(Look { things, walks, frame, art })
}

fn things_of<S>(world: &World<S>, frame: &Frame, art: &Art) -> Vec<Thing> {
    let mut triangles = triangles_of(frame, &art.models);
    fn short(value: Value) -> Value {
        match value {
            Value::Number(it) if it.is_f64() => {
                let round = (it.as_f64().unwrap_or_default() * 100.0).round() / 100.0;
                if round.fract() == 0.0 { json!(round as i64) } else { json!(round) }
            }
            Value::Array(list) => list.into_iter().map(short).collect(),
            Value::Object(fields) => fields.into_iter().map(|(key, it)| (key, short(it))).collect(),
            value => value,
        }
    }
    let name = |value: Value| match short(value) {
        Value::Array(list) => {
            format!(
                "[{}]",
                list.into_iter().map(|it| it.to_string()).collect::<Vec<_>>().join(", ")
            )
        }
        value => value.to_string().replace('"', ""),
    };
    let thing = |(id, body): (&String, &Body)| {
        let mut traits = Vec::new();
        if body.model.is_none() {
            traits.push(("shape", name(json!(body.shape))));
        }
        if body.model.is_none() || body.color != [1.0; 3] {
            traits.push(("color", name(json!(body.color))));
        }
        let mut add = |key: &'static str, value: Option<Value>| {
            traits.extend(value.map(|it| (key, name(it))))
        };
        add("model", body.model.as_ref().map(|it| json!(it)));
        add("animation", body.animation.as_ref().map(|it| json!(it.name)));
        add("lamp", body.lamp.as_ref().map(|it| json!(it)));
        add("water", body.water.as_ref().map(|it| json!(it)));
        add("effect", body.emitter.as_ref().map(|it| json!(it.effect)));
        add("tags", (!body.tags.is_empty()).then(|| json!(body.tags)));
        add("speed", body.values.get("speed").map(|it| json!(it)));
        let values: BTreeMap<_, _> =
            body.values.iter().filter(|it| !matches!(it.0.as_str(), "path" | "speed")).collect();
        add("values", (!values.is_empty()).then(|| json!(values)));
        Thing {
            id: id.clone(),
            model: body.model.clone(),
            place: body.position,
            turn: body.rotation,
            size: body.size,
            traits,
            triangles: triangles.remove(&number_of(id)).unwrap_or_default(),
            moves: false,
        }
    };
    world.bodies.iter().map(thing).collect()
}
