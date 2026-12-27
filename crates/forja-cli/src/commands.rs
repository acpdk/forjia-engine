use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use forja_core::{Game, Simulation, Status, World, first_divergence};
use forja_render::{Box3, Frame, RenderError, Renderer};
use forja_schema::{InputLog, Scene};
use serde::Serialize;
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::{read_inputs, read_scene, write_png};

const EVENTS_SHOWN: usize = 50;

#[derive(Parser)]
#[command(about = "Play and check this game without a window. Every answer is one JSON object.")]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print the JSON Schema of a file format and the actions of this game
    Schema { format: Format },
    /// Check a scene and, with --inputs, an input log
    Check {
        scene: String,
        #[arg(long)]
        inputs: Option<String>,
    },
    /// Play an input log and report how the game ended
    Run {
        #[command(flatten)]
        files: Files,
        /// Exit with 1 unless the game ends like this
        #[arg(long)]
        expect: Option<Ending>,
        /// Show this entity in the answer; may be repeated
        #[arg(long)]
        entity: Vec<String>,
    },
    /// Play an input log twice and find the first tick that differs
    Verify {
        #[command(flatten)]
        files: Files,
    },
    /// Play until a tick and save what the camera sees
    Capture {
        #[command(flatten)]
        files: Files,
        #[arg(long)]
        tick: u64,
        /// PNG file to write; replaced when it exists
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 960)]
        width: u32,
        #[arg(long, default_value_t = 540)]
        height: u32,
    },
}

#[derive(Args)]
struct Files {
    scene: String,
    #[arg(long)]
    inputs: String,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Scene,
    Input,
}

#[derive(Clone, Copy, ValueEnum)]
enum Ending {
    Playing,
    Won,
    Lost,
}

impl Cli {
    pub(crate) fn execute<G: Game>(self, game: &G) -> Envelope {
        let answer = match self.command {
            Command::Schema { format } => Ok(schema::<G>(format)),
            Command::Check { scene, inputs } => check(game, &scene, inputs.as_deref()),
            Command::Run { files, expect, entity } => play(game, &files, expect, &entity),
            Command::Verify { files } => verify(game, &files),
            Command::Capture { files, tick, out, width, height } => {
                capture(game, &files, tick, &out, (width, height))
            }
        };
        answer.unwrap_or_else(|failure| failure)
    }
}

impl Files {
    fn read<G: Game>(&self, game: &G) -> Result<(Scene, InputLog), Envelope> {
        Ok((read_scene(game, &self.scene)?, read_inputs::<G>(&self.inputs)?))
    }
}

impl From<Ending> for Status {
    fn from(ending: Ending) -> Self {
        match ending {
            Ending::Playing => Self::Playing,
            Ending::Won => Self::Won,
            Ending::Lost => Self::Lost,
        }
    }
}

fn schema<G: Game>(format: Format) -> Envelope {
    let schema = match format {
        Format::Scene => schemars::schema_for!(Scene),
        Format::Input => schemars::schema_for!(InputLog),
    };
    let data = json!({ "schema": schema, "actions": G::ACTIONS });
    Envelope::success("JSON Schema of the format", data)
}

fn check<G: Game>(game: &G, scene: &str, inputs: Option<&str>) -> Result<Envelope, Envelope> {
    let entities = read_scene(game, scene)?.entities.len();
    let ticks = inputs.map(read_inputs::<G>).transpose()?.map(|log| log.ticks);
    let data = json!({ "entities": entities, "ticks": ticks });
    Ok(Envelope::success("No mistakes found", data))
}

fn play<G: Game>(
    game: &G,
    files: &Files,
    expect: Option<Ending>,
    shown: &[String],
) -> Result<Envelope, Envelope> {
    let (scene, inputs) = files.read(game)?;
    if let Some(id) = shown.iter().find(|id| !scene.entities.iter().any(|e| e.id == **id)) {
        return Err(Envelope::bad_input(format!("the scene has no entity `{id}`"), Value::Null));
    }
    let mut simulation = Simulation::new(game, &scene, &inputs);
    simulation.run_until(u64::MAX);
    let status = simulation.status();
    let data = describe(simulation.world(), status, shown)?;
    let summary = format!("{} after {} ticks", status_name(status), simulation.world().tick);
    let hidden = simulation.world().events_total().saturating_sub(EVENTS_SHOWN as u64);
    let envelope = match expect.map(Status::from) {
        Some(expected) if expected != status => {
            Envelope::check_failed(format!("{summary}; expected {}", status_name(expected)), data)
                .with_next("Use `capture` at the tick of the last event to see what happened.")
        }
        _ => Envelope::success(summary, data),
    };
    Ok(if hidden > 0 {
        envelope.with_warning(format!("{hidden} later event(s) are not shown"))
    } else {
        envelope
    })
}

fn verify<G: Game>(game: &G, files: &Files) -> Result<Envelope, Envelope> {
    let (scene, inputs) = files.read(game)?;
    match first_divergence(game, &scene, &inputs).map_err(|error| unwritable_state(&error))? {
        None => Ok(Envelope::success("Both plays were identical", Value::Null)),
        Some(divergence) => Err(Envelope::check_failed(
            format!("The two plays differ after {} ticks", divergence.tick),
            json!(divergence),
        )
        .with_next("Look in `Game::step` for state kept outside `World` or a random source other than `World::random_u32`.")),
    }
}

fn capture<G: Game>(
    game: &G,
    files: &Files,
    tick: u64,
    out: &std::path::Path,
    (width, height): (u32, u32),
) -> Result<Envelope, Envelope> {
    let (scene, inputs) = files.read(game)?;
    let mut simulation = Simulation::new(game, &scene, &inputs);
    simulation.run_until(tick);
    let reached = simulation.world().tick;
    let renderer = Renderer::new().map_err(render_failure)?;
    let image =
        renderer.render(&frame_of(simulation.world()), width, height).map_err(render_failure)?;
    write_png(out, &image)?;
    let data = json!({
        "file": out, "tick": reached, "width": width, "height": height,
        "adapter": renderer.adapter_name(),
    });
    let envelope = Envelope::success(format!("Saved the picture of tick {reached}"), data);
    Ok(if reached < tick {
        envelope.with_warning(format!("the game or the input log ended before tick {tick}"))
    } else {
        envelope
    })
}

fn describe<S: Serialize>(
    world: &World<S>,
    status: Status,
    shown: &[String],
) -> Result<Value, Envelope> {
    let hash = world.hash().map_err(|error| unwritable_state(&error))?;
    let entities: serde_json::Map<String, Value> =
        shown.iter().map(|id| (id.clone(), json!(world.bodies.get(id)))).collect();
    Ok(json!({
        "status": status,
        "tick": world.tick,
        "hash": format!("{hash:016x}"),
        "state": world.state,
        "events": world.events().iter().take(EVENTS_SHOWN).collect::<Vec<_>>(),
        "events_total": world.events_total(),
        "entities": entities,
    }))
}

fn frame_of<S>(world: &World<S>) -> Frame {
    let boxes = world.bodies.values().map(|body| Box3 {
        position: body.position.into(),
        size: body.size.into(),
        color: body.color,
    });
    Frame { background: world.background, camera: world.camera.clone(), boxes: boxes.collect() }
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Playing => "Still playing",
        Status::Won => "Won",
        Status::Lost => "Lost",
    }
}

fn unwritable_state(error: &serde_json::Error) -> Envelope {
    Envelope::check_failed(
        format!("the game's state cannot be written as JSON: {error}"),
        Value::Null,
    )
}

fn render_failure(error: RenderError) -> Envelope {
    let summary = error.to_string();
    match error {
        RenderError::NoAdapter(_) => Envelope::tool_missing(
            summary,
            "Install a graphics driver; on Linux without a graphics card, the package mesa-vulkan-drivers.",
        ),
        RenderError::BadSize(..) => Envelope::bad_input(summary, Value::Null),
        RenderError::Gpu(_) => Envelope::check_failed(summary, Value::Null),
    }
}
