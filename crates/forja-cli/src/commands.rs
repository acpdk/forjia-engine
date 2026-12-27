use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use forja_core::{Game, Replay, Status, controls_of, first_divergence};
use forja_render::Renderer;
use forja_schema::{Bindings, InputLog, Scene, Sounds};
use serde_json::{Value, json};

use crate::envelope::Envelope;
use crate::files::{
    check_output_path, read_bindings, read_inputs, read_scene, read_sounds, write_png,
};
use crate::listen::listen;
use crate::models::{describe_models, load_models};
use crate::play::{PlayOptions, live, watch_devices};
use crate::report::{
    describe, frame_of, render_failure, status_name, unwritable_state, warn_of_hidden_events,
};

#[derive(Parser)]
#[command(about = "Play and check this game. Every answer is one JSON object.")]
pub(crate) struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print the JSON Schema of a file format and the controls of this game
    Schema { format: Format },
    /// Check a scene with its models and, when given, an input log, control bindings and sounds
    Check {
        scene: String,
        #[arg(long)]
        inputs: Option<String>,
        #[arg(long)]
        bindings: Option<String>,
        /// Also opens every audio file it names
        #[arg(long)]
        sounds: Option<String>,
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
        /// File to write, ending in .png; replaced when it exists
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 960)]
        width: u32,
        #[arg(long, default_value_t = 540)]
        height: u32,
    },
    /// Play an input log and save what the player hears, without speakers
    Listen {
        #[command(flatten)]
        files: Files,
        /// File that says which events are heard, and the music
        #[arg(long)]
        sounds: String,
        /// File to write, ending in .wav; replaced when it exists
        #[arg(long)]
        out: PathBuf,
    },
    /// Open a window for a person to play, and report the game when it closes
    Play(PlayOptions),
    /// List the controllers, wheels and joysticks connected, with the names of their controls
    Devices {
        /// Also report which controls move during this many seconds, to find out their names
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u32).range(..=600))]
        watch: u32,
    },
}

#[derive(Args)]
pub(crate) struct Files {
    pub(crate) scene: String,
    #[arg(long)]
    pub(crate) inputs: String,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Scene,
    Input,
    Bindings,
    Sounds,
}

#[derive(Clone, Copy, ValueEnum)]
enum Ending {
    Playing,
    Won,
    Lost,
}

impl Cli {
    /// Runs the command. A panic in the rules becomes an answer too; `game` is not used after it.
    pub(crate) fn execute<G: Game>(self, game: &G) -> Envelope {
        catch_unwind(AssertUnwindSafe(|| self.answer(game)))
            .unwrap_or_else(|panic| Envelope::panicked(panic.as_ref()))
    }

    fn answer<G: Game>(self, game: &G) -> Envelope {
        let answer = match self.command {
            Command::Schema { format } => Ok(schema::<G>(format)),
            Command::Check { scene, inputs, bindings, sounds } => {
                check(game, &scene, inputs.as_deref(), bindings.as_deref(), sounds.as_deref())
            }
            Command::Run { files, expect, entity } => play(game, &files, expect, &entity),
            Command::Verify { files } => verify(game, &files),
            Command::Capture { files, tick, out, width, height } => {
                capture(game, &files, tick, &out, (width, height))
            }
            Command::Listen { files, sounds, out } => listen(game, &files, &sounds, &out),
            Command::Play(options) => live(game, &options),
            Command::Devices { watch } => watch_devices(watch),
        };
        answer.unwrap_or_else(|failure| failure)
    }
}

impl Files {
    pub(crate) fn read<G: Game>(&self, game: &G) -> Result<(Scene, InputLog), Envelope> {
        let (scene, inputs) = (read_scene(game, &self.scene)?, read_inputs::<G>(&self.inputs)?);
        match inputs.check_work(&scene) {
            Some(found) => Err(Envelope::bad_file(&self.inputs, &[found])),
            None => Ok((scene, inputs)),
        }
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
        Format::Bindings => schemars::schema_for!(Bindings),
        Format::Sounds => schemars::schema_for!(Sounds),
    };
    let controls = controls_of::<G>();
    let data = json!({
        "schema": schema,
        "actions": controls.actions,
        "axes": controls.axes,
        "ticks_per_second": G::TICKS_PER_SECOND,
    });
    Envelope::success("JSON Schema of the format", data)
}

fn check<G: Game>(
    game: &G,
    scene: &str,
    inputs: Option<&str>,
    bindings: Option<&str>,
    sounds: Option<&str>,
) -> Result<Envelope, Envelope> {
    let (found, ticks) = match inputs {
        Some(inputs) => {
            let files = Files { scene: scene.to_string(), inputs: inputs.to_string() };
            let (scene, inputs) = files.read(game)?;
            (scene, Some(inputs.ticks))
        }
        None => (read_scene(game, scene)?, None),
    };
    if let Some(bindings) = bindings {
        read_bindings::<G>(bindings)?;
    }
    if let Some(sounds) = sounds {
        read_sounds(sounds)?;
    }
    let models = describe_models(&load_models(scene, &found)?);
    let data = json!({ "entities": found.entities.len(), "ticks": ticks, "models": models });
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
    let mut replay = Replay::new(game, &scene, &inputs);
    replay.run_until(u64::MAX);
    let status = replay.status();
    let data = describe(replay.world(), status, &replay.forces(), &replay.sound_loops(), shown)?;
    let summary = format!("{} after {} ticks", status_name(status), replay.world().tick());
    let envelope = match expect.map(Status::from) {
        Some(expected) if expected != status => {
            Envelope::check_failed(format!("{summary}; expected {}", status_name(expected)), data)
                .with_next("Use `capture` at the tick of the last event to see what happened.")
        }
        _ => Envelope::success(summary, data),
    };
    Ok(warn_of_hidden_events(envelope, replay.world()))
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
    check_output_path(out, "png")?;
    let (scene, inputs) = files.read(game)?;
    let models = load_models(&files.scene, &scene)?;
    let mut replay = Replay::new(game, &scene, &inputs);
    replay.run_until(tick);
    let reached = replay.world().tick();
    let mut renderer = Renderer::new().map_err(render_failure)?;
    renderer.load_models(&models).map_err(render_failure)?;
    let image =
        renderer.render(&frame_of(replay.world()), width, height).map_err(render_failure)?;
    write_png(out, &image)?;
    let data = json!({
        "file": out.display().to_string(), "tick": reached, "width": width, "height": height,
        "adapter": renderer.adapter_name(),
    });
    let envelope = Envelope::success(format!("Saved the picture of tick {reached}"), data);
    Ok(if reached < tick {
        envelope.with_warning(format!("the game or the input log ended before tick {tick}"))
    } else {
        envelope
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use forja_core::{Input, World};
    use forja_schema::Diagnostic;

    const EMPTY_SCENE: &str = r#"{"format": 1, "seed": 1, "background": [0, 0, 0], "camera":
        {"position": [0, 1, 1], "target": [0, 0, 0],
         "projection": {"kind": "orthographic", "height": 1}}, "entities": []}"#;

    /// Adds 100 to a number that holds at most 255.
    struct Overflowing;

    impl Game for Overflowing {
        type State = u8;
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) -> u8 {
            0
        }
        fn step(&self, world: &mut World<u8>, _: &Input<Self>) {
            world.state = [world.state, 100].iter().sum();
        }
        fn status(&self, _: &World<u8>) -> Status {
            Status::Playing
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn rules_that_panic_or_overflow_still_give_an_answer() {
        let folder = std::env::temp_dir().join(format!("forja-cli-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (scene, inputs) = (folder.join("scene.json"), folder.join("inputs.json"));
        std::fs::write(&scene, EMPTY_SCENE).unwrap();
        std::fs::write(&inputs, r#"{"format": 1, "ticks": 5, "spans": []}"#).unwrap();
        let (scene, inputs) = (scene.to_str().unwrap(), inputs.to_str().unwrap());
        let cli = Cli::try_parse_from(["game", "run", scene, "--inputs", inputs]).unwrap();
        let answer: Value = serde_json::from_str(&cli.execute(&Overflowing).to_json()).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(answer["ok"], false);
        assert!(answer["summary"].as_str().unwrap().contains("overflow"), "{answer}");
    }
}
