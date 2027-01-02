use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use forja_core::{Game, MAX_TICKS_PER_SECOND, Status, controls_of, first_difference};
use forja_render::Art;
use forja_schema::{Bindings, InputLog, Promises, Region, Scene, Sounds, TouchMark};
use serde_json::{Value, json};

use crate::art::uneven_images;
#[cfg(not(target_arch = "wasm32"))]
use crate::colors::describe_picture;
use crate::envelope::Envelope;
use crate::faults::Faults;
use crate::files::{read_bindings, read_inputs, read_promises, read_sounds};
use crate::flat::lost_shadows;
use crate::levels::LevelFiles;
use crate::models::describe_models;
use crate::play::{PlayOptions, live};
use crate::promises::Watch;
use crate::report::{
    describe, describe_regions, status_name, unwritable_state, warn_of_regions_away, with_warnings,
};
use crate::save::{SaveOptions, SavedGame};

#[cfg(target_arch = "wasm32")]
use crate::page_capture::capture;

/// What only a computer does.
#[cfg(not(target_arch = "wasm32"))]
use {
    crate::bot::{BotOptions, bot},
    crate::files::{check_output_path, write_png},
    crate::judge::{JudgeOptions, judge},
    crate::listen::listen,
    crate::measure::{measure, measure_play},
    crate::motion::{MotionOptions, motion},
    crate::network::{NetworkOptions, network},
    crate::play::watch_devices,
    crate::prepare_light::{PrepareLightOptions, outdated, prepare_light},
    crate::pretend::measure_presses,
    crate::rehearse::{RehearseOptions, rehearse},
    crate::report::{describe_effects, frame_of, render_failure},
    crate::save::save,
    forja_core::{Levels, Simulation},
    forja_render::Renderer,
    std::panic::{AssertUnwindSafe, catch_unwind},
};

#[cfg(all(feature = "online", not(feature = "for_players")))]
use crate::online::{JoinOptions, join};
#[cfg(all(feature = "online", not(any(target_arch = "wasm32", feature = "for_players"))))]
use {
    crate::serve::{ServeOptions, serve},
    crate::world_file::{WorldOptions, world},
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
    #[cfg(not(feature = "for_players"))]
    Schema { format: Format },
    /// Check a scene with its models and images and, when given, an input log, control bindings and sounds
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
    #[cfg(not(feature = "for_players"))]
    Run {
        #[command(flatten)]
        files: Files,
        /// Exit with 1 unless the game ends like this
        #[arg(long)]
        expect: Option<Ending>,
        /// Exit with 1 when the game breaks something that this file promises, in any tick
        #[arg(long)]
        promises: Option<String>,
        /// Also look for what goes wrong in the physics: things inside others, that fall out of the
        /// level or that tremble. A game may want them, so they do not change the exit code
        #[arg(long)]
        physics: bool,
        /// Show this entity in the answer; may be repeated
        #[arg(long)]
        entity: Vec<String>,
    },
    /// Play an input log twice and find the first tick that differs
    #[cfg(not(feature = "for_players"))]
    Verify {
        #[command(flatten)]
        files: Files,
    },
    /// Play until a tick and save what the camera sees
    #[cfg(not(feature = "for_players"))]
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
        /// What this player sees, in a game for several: 0 is the first
        #[arg(long)]
        player: Option<usize>,
        /// Also draw the touch buttons and sticks of this file, as a phone does
        #[arg(long)]
        bindings: Option<String>,
    },
    /// Compute slowly the right light of a tick, and tell which things the picture of the engine shows
    /// wrong, how much and because of which light
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    Judge(JudgeOptions),
    /// Draw some pictures that follow each other, and tell which things flicker, jump or leave a trail, how
    /// much and where
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    Motion(MotionOptions),
    /// Play some logs without a window and find where the maps of the shadows of the sun should end, for
    /// `sun.shadow_ends` of the scene
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    Rehearse(RehearseOptions),
    /// Play a log for several players over an invented bad network, and tell how each one saw the game
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    Network(NetworkOptions),
    /// Play the game that counts for players on other computers. It writes its address and its fingerprint in a
    /// first line, and how the game ended in the last
    #[cfg(all(feature = "online", not(any(target_arch = "wasm32", feature = "for_players"))))]
    Serve(ServeOptions),
    /// Write the file that several servers of one world share, in a game that says how far its players see
    #[cfg(all(feature = "online", not(any(target_arch = "wasm32", feature = "for_players"))))]
    World(WorldOptions),
    /// Play an input log at its real pace as one more player of a game that `serve` serves, without a window
    #[cfg(all(feature = "online", not(feature = "for_players")))]
    Join(JoinOptions),
    /// Play some logs without a window and compute the light that arrives from all sides at what does not
    /// move, for the file that the scene names in `look.prepared_light`. It takes some minutes
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    PrepareLight(PrepareLightOptions),
    /// Play until a tick and save the game, to go on from there with `--from`
    #[cfg(not(feature = "for_players"))]
    Save(SaveOptions),
    /// Measure how long each picture of a play takes on this computer or, with `--tick`, the one of a
    /// tick, whole and without each part
    #[cfg(not(feature = "for_players"))]
    Measure {
        #[command(flatten)]
        files: Files,
        /// Draw only the picture of this tick, many times
        #[arg(long)]
        tick: Option<u64>,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        /// How many times the picture of `--tick` is drawn
        #[arg(long, requires = "tick", default_value_t = 60, value_parser = clap::value_parser!(u32).range(1..=10_000))]
        pictures: u32,
        /// Play the log at its real pace on a pretended screen that shows this many pictures in a second,
        /// and tell how long a press takes until it is seen
        #[arg(long, conflicts_with = "tick", value_parser = clap::value_parser!(u32).range(1..=1000))]
        screen: Option<u32>,
        /// The same as in `play`, on the screen of `--screen`
        #[arg(long, requires = "screen", value_parser = clap::value_parser!(u32).range(1..=i64::from(MAX_TICKS_PER_SECOND)))]
        fps: Option<u32>,
    },
    /// Play an input log and save what the player hears, without speakers
    #[cfg(not(feature = "for_players"))]
    Listen {
        #[command(flatten)]
        files: Files,
        /// File that says which events are heard, and the music
        #[arg(long)]
        sounds: String,
        /// File to write, ending in .wav; replaced when it exists
        #[arg(long)]
        out: PathBuf,
        /// Each sound comes from its side as around a head; only for headphones
        #[arg(long)]
        headphones: bool,
    },
    /// Open a window for a person to play, and report the game when it closes
    Play(PlayOptions),
    /// Let the bot of ForjIA play, step by step and without a window: `forjia play run` starts it
    #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
    Bot(BotOptions),
    /// List the controllers, wheels and joysticks connected, with the names of their controls
    #[cfg(not(feature = "for_players"))]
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
    #[command(flatten)]
    pub(crate) from: SavedGame,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Scene,
    Region,
    Input,
    Bindings,
    Sounds,
    Promises,
}

#[derive(Clone, Copy, ValueEnum)]
enum Ending {
    Playing,
    Won,
    Lost,
}

impl Cli {
    /// Runs the command. A panic in the rules becomes an answer too; `game` is not used after it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn execute<G: Game>(self, game: &G) -> Envelope {
        // Only a browser makes a command wait for something else than this thread.
        catch_unwind(AssertUnwindSafe(|| pollster::block_on(self.answer(game))))
            .unwrap_or_else(|panic| Envelope::panicked(panic.as_ref()))
    }

    pub(crate) async fn answer<G: Game>(self, game: &G) -> Envelope {
        let answer = match self.command {
            #[cfg(not(feature = "for_players"))]
            Command::Schema { format } => Ok(schema::<G>(format)),
            Command::Check { scene, inputs, bindings, sounds } => {
                check(game, &scene, inputs.as_deref(), bindings.as_deref(), sounds.as_deref())
            }
            #[cfg(not(feature = "for_players"))]
            Command::Run { files, expect, promises, physics, entity } => {
                play(game, &files, expect, (promises.as_deref(), physics), &entity)
            }
            #[cfg(not(feature = "for_players"))]
            Command::Verify { files } => verify(game, &files),
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Capture { files, tick, out, width, height, player, bindings } => {
                let who = (player, bindings.as_deref());
                capture(game, &files, tick, &out, (width, height), who)
            }
            #[cfg(all(target_arch = "wasm32", not(feature = "for_players")))]
            Command::Capture { files, tick, bindings, .. } => {
                capture(game, &files, tick, bindings.as_deref()).await
            }
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Save(options) => save(game, &options),
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Judge(options) => judge(game, &options),
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Motion(options) => motion(game, &options),
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Rehearse(options) => rehearse(game, &options),
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Network(options) => network(game, &options),
            #[cfg(all(
                feature = "online",
                not(any(target_arch = "wasm32", feature = "for_players"))
            ))]
            Command::Serve(options) => serve(game, &options),
            #[cfg(all(
                feature = "online",
                not(any(target_arch = "wasm32", feature = "for_players"))
            ))]
            Command::World(options) => world::<G>(&options),
            #[cfg(all(feature = "online", not(feature = "for_players")))]
            Command::Join(options) => join(game, &options).await,
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::PrepareLight(options) => prepare_light(game, &options),
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Measure { files, tick, width, height, pictures, screen, fps } => {
                let size = (width, height);
                match (tick, screen) {
                    (Some(tick), _) => measure(game, &files, tick, size, pictures),
                    (None, Some(rate)) => measure_presses(game, &files, size, (rate, fps)),
                    (None, None) => measure_play(game, &files, size),
                }
            }
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Listen { files, sounds, out, headphones } => {
                listen(game, &files, &sounds, &out, headphones)
            }
            Command::Play(options) => live(game, &options).await,
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Devices { watch } => watch_devices(watch).await,
            #[cfg(not(any(target_arch = "wasm32", feature = "for_players")))]
            Command::Bot(options) => bot(game, &options),
            #[cfg(all(target_arch = "wasm32", not(feature = "for_players")))]
            _ => Err(Envelope::tool_missing(
                "a browser only does `schema`, `check`, `run`, `verify`, `capture` and `play`",
                "Run this command with the program of the game on a computer.",
            )),
        };
        answer.unwrap_or_else(|failure| failure)
    }
}

impl Files {
    pub(crate) fn read<G: Game>(&self, game: &G) -> Result<(LevelFiles, InputLog), Envelope> {
        let levels = LevelFiles::read(game, &self.scene)?;
        let inputs = read_inputs::<G>(&self.inputs)?;
        match levels.check_work(&inputs) {
            Some(found) => Err(Envelope::bad_file(&self.inputs, &[found])),
            None => Ok((levels, inputs)),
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
        Format::Region => schemars::schema_for!(Region),
        Format::Input => schemars::schema_for!(InputLog),
        Format::Bindings => schemars::schema_for!(Bindings),
        Format::Sounds => schemars::schema_for!(Sounds),
        Format::Promises => schemars::schema_for!(Promises),
    };
    let controls = controls_of::<G>();
    let data = json!({
        "schema": schema,
        "actions": controls.actions,
        "axes": controls.axes,
        "players": controls.players,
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
    let (levels, ticks) = match inputs {
        Some(inputs) => {
            let files = Files {
                scene: scene.to_string(),
                inputs: inputs.to_string(),
                from: SavedGame::default(),
            };
            let (levels, inputs) = files.read(game)?;
            (levels, Some(inputs.ticks))
        }
        None => (LevelFiles::read(game, scene)?, None),
    };
    let load = |level: Option<&str>| {
        let art = levels.load_art(level, None)?;
        if let Some(bindings) = bindings {
            read_bindings::<G>(bindings, &art.fonts)?;
        }
        Ok::<_, Envelope>(art)
    };
    let art = load(None)?;
    let mut old = Vec::from_iter(old_light(game, &levels, None, &art));
    for level in levels.names() {
        old.extend(old_light(game, &levels, Some(level), &load(Some(level))?));
    }
    if let Some(sounds) = sounds {
        read_sounds(sounds)?;
    }
    let models = describe_models(&art.models);
    let data = json!({ "entities": levels.first.entities.len(), "ticks": ticks, "models": models,
        "levels": levels.names().collect::<Vec<_>>(),
        "regions": levels.scenes().filter_map(|(file, scene)| {
            Some((file, describe_regions(scene.regions.as_ref()?)))
        }).collect::<BTreeMap<_, _>>() });
    let envelope = Envelope::success("No mistakes found", data);
    let warnings = levels.scenes().flat_map(|(file, scene)| {
        let warnings = uneven_images(scene).into_iter().chain(lost_shadows(scene));
        warnings.map(move |warning| format!("{file}: {warning}"))
    });
    let warnings = warnings.chain(old);
    Ok(warnings.fold(envelope, Envelope::with_warning))
}

/// Whether the light that was computed for a level is no longer its own.
#[cfg(not(target_arch = "wasm32"))]
fn old_light<G: Game>(
    game: &G,
    levels: &LevelFiles,
    level: Option<&str>,
    art: &Art,
) -> Option<String> {
    let level = Levels { first: levels.scene(level), ..levels.levels() };
    outdated(art, &frame_of::<G>(Simulation::new(game, level).world()))
}

#[cfg(target_arch = "wasm32")]
fn old_light<G: Game>(_: &G, _: &LevelFiles, _: Option<&str>, _: &Art) -> Option<String> {
    None
}

fn play<G: Game>(
    game: &G,
    files: &Files,
    expect: Option<Ending>,
    (promises, physics): (Option<&str>, bool),
    shown: &[String],
) -> Result<Envelope, Envelope> {
    let (levels, inputs) = files.read(game)?;
    let mut replay = files.from.replay(game, &levels, &inputs)?;
    let is_known = |id: &String| replay.world().bodies.contains_key(id) || levels.has_entity(id);
    if let Some(id) = shown.iter().find(|id| !is_known(id)) {
        return Err(Envelope::bad_input(format!("the scene has no entity `{id}`"), Value::Null));
    }
    let promises = promises.map(read_promises).transpose()?;
    let mut watch = promises.as_ref().map(Watch::new);
    let mut faults = physics.then(|| Faults::new(G::TICK_SECONDS));
    if watch.is_some() || faults.is_some() {
        let mut goes_on = true;
        while goes_on {
            if let Some(watch) = &mut watch {
                watch.look(replay.world()).map_err(|error| unwritable_state(&error))?;
            }
            if let Some(faults) = &mut faults {
                faults.look(replay.world());
            }
            goes_on = replay.step();
        }
    } else {
        replay.run_until(u64::MAX);
    }
    let status = replay.status();
    let mut data =
        describe(replay.world(), status, &replay.forces(), &replay.sound_loops(), shown)?;
    if let (Some(watch), Some(fields)) = (&watch, data.as_object_mut()) {
        fields.insert("promises".into(), watch.describe());
    }
    if let (Some(faults), Some(fields)) = (&faults, data.as_object_mut()) {
        fields.insert("physics".into(), faults.describe());
    }
    let summary = format!("{} after {} ticks", status_name(status), replay.world().ticks_played());
    let broken = watch.as_ref().and_then(Watch::first_broken);
    let envelope = match (expect.map(Status::from), broken) {
        (_, Some((tick, broken))) => Envelope::check_failed(format!("{summary}; {broken}"), data)
            .with_next(format!("Use `capture` with `--tick {tick}` to see it.")),
        (Some(expected), None) if expected != status => {
            Envelope::check_failed(format!("{summary}; expected {}", status_name(expected)), data)
                .with_next("Use `capture` at the tick of the last event to see what happened.")
        }
        _ => Envelope::success(summary, data),
    };
    let unused = watch.iter().flat_map(Watch::never_checked);
    let warnings = unused.chain(faults.and_then(|it| it.warning()));
    let envelope = warnings.fold(envelope, Envelope::with_warning);
    let envelope = warn_of_regions_away(envelope, replay.world(), shown);
    Ok(with_warnings(envelope, replay.world()))
}

fn verify<G: Game>(game: &G, files: &Files) -> Result<Envelope, Envelope> {
    let (levels, inputs) = files.read(game)?;
    match first_difference(|| files.from.replay(game, &levels, &inputs))? {
        None => Ok(Envelope::success("Both plays were identical", Value::Null)),
        Some(divergence) => Err(Envelope::check_failed(
            format!("The two plays differ after {} ticks", divergence.tick),
            json!(divergence),
        )
        .with_next("Look in `Game::step` for state kept outside `World` or a random source other than `World::random_u32`, or in `Game::State` for a `Clone` that leaves something out.")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn capture<G: Game>(
    game: &G,
    files: &Files,
    tick: u64,
    out: &std::path::Path,
    (width, height): (u32, u32),
    (player, bindings): (Option<usize>, Option<&str>),
) -> Result<Envelope, Envelope> {
    check_output_path(out, "png")?;
    let (levels, inputs) = files.read(game)?;
    if player.is_some_and(|player| player >= G::PLAYERS) {
        let summary = format!("--player must be less than {}", G::PLAYERS);
        return Err(Envelope::bad_input(summary, Value::Null)
            .with_next("`Game::PLAYERS` says how many players the game can have."));
    }
    let mut replay = files.from.replay_until(game, &levels, &inputs, tick)?;
    let art = levels.load_art(replay.world().level(), replay.world().look.as_ref())?;
    let marks = marks_of::<G>(bindings, &art, (width, height))?;
    let reached = replay.world().ticks_played();
    let mut renderer = Renderer::new().map_err(render_failure)?;
    renderer.load(&art).map_err(render_failure)?;
    let frame = match player {
        Some(player) => replay.as_seen_by(player, |seen| frame_of::<G>(seen.world())),
        None => frame_of::<G>(replay.world()),
    };
    let image = renderer.render_with(&frame, &marks, width, height).map_err(render_failure)?;
    write_png(out, &image)?;
    let shown = renderer.count_particles(&frame, width, height);
    let (effects, unknown) = describe_effects(replay.world(), &shown);
    let data = json!({
        "file": out.display().to_string(), "tick": reached, "width": width, "height": height,
        "adapter": renderer.adapter_name(), "light": describe_picture(&image),
        "effects": effects,
    });
    let envelope = Envelope::success(format!("Saved the picture of tick {reached}"), data);
    let envelope = unknown.into_iter().fold(envelope, Envelope::with_warning);
    Ok(warn_of_early_end(envelope, reached, tick))
}

/// The touch buttons and sticks of a file of bindings, as they are before any finger.
pub(crate) fn marks_of<G: Game>(
    bindings: Option<&str>,
    art: &Art,
    (width, height): (u32, u32),
) -> Result<Vec<TouchMark>, Envelope> {
    let Some(path) = bindings else { return Ok(Vec::new()) };
    Ok(read_bindings::<G>(path, &art.fonts)?.touch_pad().marks_at_rest(width, height))
}

/// Says it when the picture is of an earlier tick than the one that was asked for.
pub(crate) fn warn_of_early_end(envelope: Envelope, reached: u64, tick: u64) -> Envelope {
    if reached < tick {
        envelope.with_warning(format!("the game or the input log ended before tick {tick}"))
    } else {
        envelope
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use forja_core::{Input, MenuControls, World};
    use forja_schema::Diagnostic;

    pub(crate) const EMPTY_SCENE: &str = r#"{"format": 2, "seed": 1, "background": [0, 0, 0], "camera":
        {"position": [0, 1, 1], "target": [0, 0, 0],
         "projection": {"kind": "orthographic", "height": 1}}, "entities": []}"#;

    /// Adds 100 to a number that holds at most 255.
    pub(crate) struct Overflowing;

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

    /// Runs a command of `game` with `scene.json`, `inputs.json` and `files` in a folder.
    #[allow(clippy::disallowed_methods)]
    pub(crate) fn answer<G: Game>(
        game: &G,
        scene: &str,
        files: &[(&str, &[u8])],
        tail: &[&str],
    ) -> Answer {
        // Tests run at the same time, each in its thread.
        let test = std::thread::current().name().unwrap().replace("::", "-");
        let folder = format!("forja-cli-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let path = |file: &str| folder.join(file).to_str().unwrap().to_string();
        std::fs::write(path("scene.json"), scene).unwrap();
        std::fs::write(path("inputs.json"), r#"{"format": 1, "ticks": 5, "spans": []}"#).unwrap();
        for (file, bytes) in files {
            std::fs::create_dir_all(folder.join(file).parent().unwrap()).unwrap();
            std::fs::write(path(file), bytes).unwrap();
        }
        let (scene, inputs, out) = (path("scene.json"), path("inputs.json"), path("out.png"));
        let start = ["game", tail[0], &scene, "--inputs", &inputs];
        let mut arguments = start.map(str::to_string).to_vec();
        arguments.extend(tail[1..].iter().map(ToString::to_string));
        if tail[0] == "capture" {
            arguments.extend(["--out".to_string(), out.clone()]);
        }
        let cli = Cli::try_parse_from(arguments).unwrap();
        let json = serde_json::from_str(&cli.execute(game).to_json()).unwrap();
        let picture = std::fs::read(&out).unwrap_or_default();
        std::fs::remove_dir_all(&folder).unwrap();
        Answer { json, picture }
    }

    pub(crate) struct Answer {
        pub(crate) json: Value,
        pub(crate) picture: Vec<u8>,
    }

    #[test]
    fn rules_that_panic_or_overflow_still_give_an_answer() {
        let answer = answer(&Overflowing, EMPTY_SCENE, &[], &["run"]).json;
        assert_eq!(answer["ok"], false);
        assert!(answer["summary"].as_str().unwrap().contains("overflow"), "{answer}");
    }

    #[test]
    fn the_levels_of_a_game_may_lead_back_and_have_limits() {
        let leading_to = |name: String| {
            EMPTY_SCENE
                .replace("\"entities\"", &format!(r#""levels": ["{name}", "l0"], "entities""#))
        };
        let check = |count: usize, scene: &dyn Fn(usize) -> String| {
            let files: Vec<_> = (0..count).map(|i| (format!("l{i}.json"), scene(i))).collect();
            let files: Vec<_> =
                files.iter().map(|(name, text)| (name.as_str(), text.as_bytes())).collect();
            answer(&Overflowing, &leading_to("l0".to_string()), &files, &["check"]).json
        };
        let ring = |count: usize| check(count, &|i| leading_to(format!("l{}", (i + 1) % count)));
        let found = ring(100);
        assert_eq!(found["data"]["levels"].as_array().unwrap().len(), 100, "{found}");
        assert!(ring(101)["summary"].as_str().unwrap().contains("more than 100 levels"));

        let large = " ".repeat(14 * 1024 * 1024);
        let found = check(5, &|i| leading_to(format!("l{}", (i + 1) % 5)) + &large);
        assert!(found["summary"].as_str().unwrap().contains("67108864 bytes"), "{found}");
    }

    /// Turns the sprite of `hero` at the second tick.
    struct Jumper;

    impl Game for Jumper {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, _: &Input<Self>) {
            let tick = world.tick();
            let sprite = world.bodies.get_mut("hero").and_then(|body| body.sprite.as_mut());
            if let Some(sprite) = sprite.filter(|_| tick >= 2) {
                sprite.play("jump", tick);
            }
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn rehearse_finds_ends_that_the_scene_takes_and_only_with_perspective() {
        let with = |projection: &str, ends: &str| {
            format!(
                r#"{{"format": 2, "seed": 1, "background": [0, 0, 0],
                "camera": {{"position": [0, 1.7, 0], "target": [0, 0.5, -4], "projection": {projection}}},
                "sun": {{"direction": [1, 2, 0], "color": [1, 1, 1], "ambient": [0, 0, 0]{ends}}},
                "entities": [{{"id": "floor", "position": [0, -0.5, 0], "size": [600, 1, 600],
                               "color": [1, 1, 1]}}]}}"#
            )
        };
        let perspective = r#"{"kind": "perspective", "fov_degrees": 60}"#;
        let found = answer(&Jumper, &with(perspective, ""), &[], &["rehearse"]).json;
        let data = &found["data"];
        let coarser = &data["times_coarser_than_the_picture"];
        assert!(coarser["with"].as_f64() < coarser["without"].as_f64(), "{found}");
        // The scene that has them is a good one, and they come out the same.
        let ends = format!(r#", "shadow_ends": {}"#, data["shadow_ends"]);
        let again = answer(&Jumper, &with(perspective, &ends), &[], &["rehearse"]).json;
        assert_eq!(&again["data"], data);
        let flat = with(r#"{"kind": "orthographic", "height": 4}"#, "");
        assert_eq!(answer(&Jumper, &flat, &[], &["rehearse"]).json["ok"], false);
    }

    #[test]
    fn capture_says_how_many_particles_each_entity_shows() {
        let scene = r#"{"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 4}},
            "effects": {"fire": {"count": 30, "life": 1, "size": [0.5, 0.5], "begun": true,
                                 "color": [[1, 1, 1], [1, 1, 1]]}},
            "entities": [{"id": "hero", "position": [0, 0, 0], "size": [1, 1, 1], "color": [1, 1, 1],
                          "emitter": {"effect": "fire"}}]}"#;
        let options = ["capture", "--width", "32", "--height", "32", "--tick", "0"];
        let answer = answer(&Jumper, scene, &[], &options);
        let effect = &answer.json["data"]["effects"][0];
        assert_eq!((&effect["entity"], &effect["effect"]), (&json!("hero"), &json!("fire")));
        assert!(effect["particles"].as_u64() > Some(20), "{}", answer.json);
        assert!(
            effect["covers"].as_f64().is_some_and(|it| it > 0.1 && it < 1.0),
            "{}",
            answer.json
        );
    }

    #[test]
    fn capture_shows_the_sprites_and_maps_that_the_rules_change() {
        let mut image = Vec::new();
        let mut encoder = png::Encoder::new(&mut image, 3, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[250, 0, 0, 0, 250, 0, 0, 0, 250]).unwrap();
        writer.finish().unwrap();
        let scene = r#"{"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 16}},
            "pixels": {"width": 16, "height": 16},
            "sheets": {"a": {"image": "a.png", "cell": [1, 1], "animations": {
                "stand": {"cells": [0]}, "jump": {"cells": [1, 0]}, "sky": {"cells": [2]}}}},
            "maps": {"back": {"sheet": "a", "legend": {"s": "sky"}, "rows": ["ss", "s."]}},
            "entities": [
                {"id": "hero", "position": [0.5, 0.5, 1], "size": [1, 1, 1], "color": [1, 1, 1],
                 "sprite": {"sheet": "a", "animation": "stand"}},
                {"id": "back", "position": [0, 0, 0], "size": [2, 2, 1], "color": [1, 1, 1],
                 "map": "back"}]}"#;
        let files = [("a.png", &image[..])];
        let (red, green, blue, black) = ([250, 0, 0], [0, 250, 0], [0, 0, 250], [0; 3]);
        // The jump starts at tick 2 with green, and one tick later it shows red.
        for (tick, hero) in [("1", red), ("2", red), ("3", red), ("4", green)] {
            let options = ["capture", "--width", "32", "--height", "32", "--tick", tick];
            let answer = answer(&Jumper, scene, &files, &options);
            assert_eq!(answer.json["ok"], true, "{}", answer.json);
            let decoder = png::Decoder::new(std::io::Cursor::new(answer.picture));
            let mut reader = decoder.read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            let pixel = |x: usize, y: usize| rgba[(y * 32 + x) * 4..][..3].to_vec();
            let found = [pixel(16, 14), pixel(14, 14), pixel(15, 17), pixel(17, 17)];
            assert_eq!(found, [hero, blue, blue, black], "tick {tick}");
        }
    }

    /// From the second tick, 1 tick a second, makes the model of `hero` bend and shows all of each
    /// shape that its expression names.
    struct Bender;

    impl Game for Bender {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];
        const TICKS_PER_SECOND: u32 = 1;

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, _: &Input<Self>) {
            let tick = world.tick();
            let animation = world.bodies.get_mut("hero").and_then(|body| body.animation.as_mut());
            if let Some(animation) = animation.filter(|_| tick >= 2) {
                animation.play_once("arm_bend", tick);
            }
            if let Some(body) = world.bodies.get_mut("hero").filter(|_| tick >= 2) {
                body.expression.values_mut().for_each(|weight| *weight = 1.0);
            }
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn check_lists_the_animations_and_capture_shows_the_one_the_rules_play() {
        let scene = r#"{"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 4}},
            "models": {"arm": "arm.glb"},
            "entities": [{"id": "hero", "position": [0, 0, 0], "size": [2, 2, 1],
                          "color": [1, 1, 1], "model": "arm",
                          "animation": {"name": "arm_slide", "speed": 0, "fade": 0}}]}"#;
        let model = crate::common::arm().finish();
        let files = [("arm.glb", &model[..])];
        let found = answer(&Bender, scene, &files, &["check"]).json;
        assert_eq!(
            found["data"]["models"]["arm"]["animations"],
            serde_json::json!({"arm_bend": 1.0, "arm_slide": 1.0}),
            "{found}"
        );
        let wrong = scene.replace("arm_slide", "fly");
        let found = answer(&Bender, &wrong, &files, &["check"]).json;
        let found = &found["data"]["diagnostics"][0];
        assert_eq!(found["path"], "entities[0].animation.name");
        assert!(found["message"].as_str().unwrap().contains("arm_bend, arm_slide"), "{found}");
        for (tick, is_bent) in [("1", false), ("2", false), ("3", true)] {
            let options = ["capture", "--width", "100", "--height", "100", "--tick", tick];
            let picture = answer(&Bender, scene, &files, &options).picture;
            let mut reader = png::Decoder::new(std::io::Cursor::new(picture)).read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            let is_white = |x: usize, y: usize| rgba[(y * 100 + x) * 4] == 255;
            assert_eq!([is_white(50, 30), is_white(30, 50)], [!is_bent, is_bent], "{tick}");
        }
    }

    #[test]
    fn capture_shows_cloth_and_hair_and_check_knows_their_bones() {
        // Both are white and cover the middle; without them the hero is out of the picture.
        let scene = |soft: &str| {
            format!(
                r#"{{"format": 2, "seed": 1, "background": [0, 0, 0],
                "sun": {{"direction": [0, 0, 1], "color": [2, 2, 2], "ambient": [1, 1, 1]}},
                "camera": {{"position": [0, 0, 5], "target": [0, 0, 0],
                           "projection": {{"kind": "orthographic", "height": 4}}}},
                "models": {{"arm": "arm.glb"}},
                "entities": [{{"id": "hero", "position": [50, 0, 0], "size": [2, 2, 1],
                              "color": [1, 1, 1], "model": "arm"}},
                             {{"id": "soft", "position": [0, 0, 0], "size": [1, 1, 1],
                              "color": [1, 1, 1]{soft}}}]}}"#
            )
        };
        let mut glb = crate::common::arm();
        glb.document["nodes"][1]["name"] = serde_json::json!("Shoulder");
        let model = glb.finish();
        let files = [("arm.glb", &model[..])];
        for soft in [r#", "cloth": {}"#, r#", "hair": {"length": 0.2}"#] {
            let options = ["capture", "--width", "41", "--height", "41", "--tick", "1"];
            let answer = answer(&Jumper, &scene(soft), &files, &options);
            assert_eq!(answer.json["ok"], true, "{}", answer.json);
            let decoder = png::Decoder::new(std::io::Cursor::new(answer.picture));
            let mut reader = decoder.read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            let middle = rgba[(20 * 41 + 20) * 4];
            assert!(middle > 100 && rgba[0] == 0, "{soft}: {middle}");
        }
        let cape = scene(r#", "cloth": {}, "worn": {"by": "hero", "bone": "shoulder"}"#);
        let found = answer(&Jumper, &cape, &files, &["check"]).json;
        assert_eq!(found["data"]["models"]["arm"]["bones"], serde_json::json!(["shoulder"]));
        let run = answer(&Jumper, &cape, &files, &["run", "--entity", "soft"]).json;
        let soft = &run["data"]["entities"]["soft"]["soft"];
        assert!(soft["stretch"].as_f64().unwrap() < 0.1, "{run}");
        let wrong = cape.replace(r#""shoulder""#, r#""tail""#);
        let found = answer(&Jumper, &wrong, &files, &["check"]).json;
        let found = &found["data"]["diagnostics"][0];
        assert_eq!(
            (&found["code"], &found["path"]),
            (&"unknown_bone".into(), &"entities[1].worn.bone".into())
        );
        assert!(found["message"].as_str().unwrap().contains("shoulder"), "{found}");
    }

    #[test]
    fn check_lists_the_shapes_and_capture_shows_the_expression_of_the_rules() {
        let scene = r#"{"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 4}},
            "models": {"face": "face.glb"},
            "entities": [{"id": "hero", "position": [0, 0, 0], "size": [2, 2, 1],
                          "color": [1, 1, 1], "model": "face", "expression": {"shape_2": 0}}]}"#;
        let model = crate::common::face().finish();
        let files = [("face.glb", &model[..])];
        let found = answer(&Bender, scene, &files, &["check"]).json;
        let shapes = serde_json::json!(["mouth_open", "shape_2"]);
        assert_eq!(found["data"]["models"]["face"]["shapes"], shapes, "{found}");
        let wrong = scene.replace("shape_2", "smile");
        let found = answer(&Bender, &wrong, &files, &["check"]).json;
        let found = &found["data"]["diagnostics"][0];
        assert_eq!(found["code"], "unknown_shape");
        assert_eq!(found["path"], "entities[0].expression.smile");
        assert!(found["message"].as_str().unwrap().contains("mouth_open, shape_2"), "{found}");
        for (tick, is_up) in [("1", false), ("2", false), ("3", true)] {
            let options = ["capture", "--width", "100", "--height", "100", "--tick", tick];
            let picture = answer(&Bender, scene, &files, &options).picture;
            let mut reader = png::Decoder::new(std::io::Cursor::new(picture)).read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            let is_white = |x: usize, y: usize| rgba[(y * 100 + x) * 4] == 255;
            assert_eq!([is_white(50, 10), is_white(50, 60)], [is_up, !is_up], "{tick}");
        }
    }

    #[test]
    fn measure_says_what_a_picture_takes_with_and_without_its_parts() {
        let options =
            ["measure", "--width", "8", "--height", "8", "--tick", "0", "--pictures", "3"];
        let answer = answer(&Jumper, EMPTY_SCENE, &[], &options).json;
        assert_eq!(answer["ok"], true, "{answer}");
        let of = &answer["data"];
        let times = &of["milliseconds"];
        assert!(times["middle"].as_f64().unwrap() > 0.0, "{answer}");
        assert!(times["slowest"].as_f64() >= times["middle"].as_f64(), "{answer}");
        assert!(times["nothing_moved"].as_f64().unwrap() > 0.0, "{answer}");
        let on_card = &of["milliseconds_on_card"];
        assert!(on_card.is_null() || on_card[0]["part"] == "all", "{answer}");
        assert_eq!(of["milliseconds_without"].as_object().unwrap().len(), 23, "{answer}");
    }

    #[test]
    fn measure_draws_every_picture_that_a_play_would_show() {
        let options = ["measure", "--width", "8", "--height", "8"];
        let of = &answer(&Jumper, EMPTY_SCENE, &[], &options).json["data"];
        // 5 ticks at 120 per second: the pictures of ticks 0, 2 and 4.
        assert_eq!((&of["pictures"], &of["tick"]), (&json!(3), &json!(5)), "{of}");
        assert!(of["draw_ms"]["longest"].as_f64().unwrap() > 0.0, "{of}");
        assert!(of["draw_ms"]["longest"].as_f64() >= of["draw_ms"]["middle"].as_f64(), "{of}");
        assert_eq!(of["worst"]["ms"], of["draw_ms"]["longest"]);
        assert!(of["rules_ms"]["middle"].is_number(), "{of}");
    }

    #[test]
    fn measure_says_how_long_a_press_takes_to_be_seen_without_a_window() {
        let options = ["measure", "--width", "8", "--height", "8", "--screen", "60"];
        let answer = answer(&Jumper, EMPTY_SCENE, &[], &options).json;
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["data"]["tick"], 5, "{answer}");
        let presses = &answer["data"]["pictures"]["presses"];
        assert!(presses["count"].as_u64().unwrap() > 0, "{answer}");
        let stages = ["to_read_ms", "to_drawing_ms", "to_picture_ms", "to_screen_ms"];
        let times = stages.map(|stage| presses[stage]["longest"].as_f64().unwrap());
        assert!(times.is_sorted() && times[3] > 0.0, "{answer}");
    }

    /// Moves with one axis.
    struct Slider;

    impl Game for Slider {
        type State = ();
        type Action = ();
        type Axis = ();
        const ACTIONS: &'static [(&'static str, ())] = &[];
        const AXES: &'static [(&'static str, ())] = &[("x", ())];

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, _: &mut World<()>, _: &Input<Self>) {}
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)]
    fn capture_shows_the_touch_controls_and_check_their_letters() {
        let scene = EMPTY_SCENE.replace("\"entities\"", r#""fonts": {"f": "f.ttf"}, "entities""#);
        let run = |label: &str, tail: &[&str]| {
            let bindings = format!(
                r#"{{"format": 1, "axes": {{"x": [{{"source": "touch:move.x"}}]}}, "touch": {{"move":
                {{"kind": "stick", "corner": "top_left", "offset": [0.5, 0.5], "radius": 0.4,
                  "label": {{"text": "{label}", "font": "f"}}}}}}}}"#
            );
            // `answer` removes its folder, so the bindings go beside it.
            let test = format!("forja-cli-touch-{}.json", std::process::id());
            let path = std::env::temp_dir().join(test);
            std::fs::write(&path, bindings).unwrap();
            let tail = [tail, &["--bindings", path.to_str().unwrap()]].concat();
            let files = [("f.ttf", &crate::letters::letters()[..])];
            let answer = answer(&Slider, &scene, &files, &tail);
            std::fs::remove_file(&path).unwrap();
            answer
        };
        let options = ["capture", "--width", "100", "--height", "100", "--tick", "1"];
        let shown = run("+", &options);
        assert_eq!(shown.json["ok"], true, "{}", shown.json);
        let decoder = png::Decoder::new(std::io::Cursor::new(shown.picture));
        let mut reader = decoder.read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut rgba).unwrap();
        let red = |x: usize, y: usize| rgba[(y * 100 + x) * 4];
        // Nothing, the line of the stick, and the letter on its knob.
        assert_eq!(red(2, 2), 0);
        assert!((100..200).contains(&red(11, 50)), "{}", red(11, 50));
        assert!((40..60).any(|y| red(50, y) == 255));
        let found = run("h", &["check"]).json;
        let found = &found["data"]["diagnostics"][0];
        assert_eq!(found["code"], "missing_letter");
        assert_eq!(found["path"], "touch.move.label.text");
    }

    /// Opens the menu `start` in its first tick.
    pub(crate) struct Opener;

    impl Game for Opener {
        type State = ();
        type Action = u8;
        type Axis = ();
        const ACTIONS: &'static [(&'static str, u8)] =
            &[("up", 0), ("down", 1), ("yes", 2), ("no", 3)];
        const MENU_CONTROLS: Option<MenuControls<u8>> =
            Some(MenuControls { previous: 0, next: 1, accept: 2, back: 3 });

        fn check_scene(&self, _: &Scene) -> Vec<Diagnostic> {
            Vec::new()
        }
        fn start(&self, _: &Scene) {}
        fn step(&self, world: &mut World<()>, _: &Input<Self>) {
            world.open_menu("start");
        }
        fn status(&self, _: &World<()>) -> Status {
            Status::Playing
        }
    }

    #[test]
    fn a_menu_is_seen_in_the_answer_and_in_the_picture() {
        let menu = |last: &str| {
            let menu = format!(
                r#""fonts": {{"f": "f.ttf"}}, "menus": {{"start": {{"font": "f", "size": 0.5,
                "chosen_color": [1, 0, 0], "entries": [{{"name": "go", "text": "+"}},
                {{"name": "leave", "text": "{last}"}}]}}}}, "entities""#
            );
            EMPTY_SCENE.replace("\"entities\"", &menu)
        };
        let files = [("f.ttf", &crate::letters::letters()[..])];
        let told = answer(&Opener, &menu("+"), &files, &["run"]).json;
        let expected = json!({"name": "start", "chosen": "go", "entries": ["go", "leave"]});
        assert_eq!(
            (&told["data"]["menu"], &told["data"]["tick"]),
            (&expected, &json!(5)),
            "{told}"
        );

        let options = ["capture", "--width", "100", "--height", "100", "--tick", "2"];
        let shown = answer(&Opener, &menu("+"), &files, &options);
        let decoder = png::Decoder::new(std::io::Cursor::new(shown.picture));
        let mut reader = decoder.read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut rgba).unwrap();
        let green = |rows: std::ops::Range<usize>| {
            let pixels = rows.flat_map(|y| (0..100).map(move |x| (y * 100 + x) * 4));
            let drawn: Vec<_> = pixels.filter(|at| rgba[*at] == 255).collect();
            assert!(!drawn.is_empty());
            drawn.into_iter().map(|at| rgba[at + 1]).max()
        };
        assert_eq!([green(0..50), green(50..100)], [Some(0), Some(255)], "red, and then white");

        let found = answer(&Opener, &menu("h"), &files, &["check"]).json;
        let found = &found["data"]["diagnostics"][0];
        assert_eq!(
            (&found["code"], &found["path"]),
            (&json!("missing_letter"), &json!("menus.start.entries[1].text"))
        );
        let titled = menu("+").replace("\"entries\"", "\"title\": \"h\", \"entries\"");
        let found = answer(&Opener, &titled, &files, &["check"]).json;
        assert_eq!(found["data"]["diagnostics"][0]["path"], "menus.start.title");
        let found = answer(&Slider, &menu("+"), &files, &["check"]).json;
        assert_eq!(found["data"]["diagnostics"][0]["code"], "menus_without_controls");
    }

    #[test]
    fn capture_shows_the_letters_of_a_thing() {
        let scene = r#"{"format": 2, "seed": 1, "background": [0, 0, 0],
            "camera": {"position": [0, 0, 5], "target": [0, 0, 0],
                       "projection": {"kind": "orthographic", "height": 2}},
            "fonts": {"f": "f.ttf"},
            "entities": [{"id": "hero", "position": [0, 0, 0], "size": [1, 1, 1],
                          "color": [0, 0, 0],
                          "label": {"text": "+", "font": "f", "place": "above", "size": 0.5}}]}"#;
        let files = [("f.ttf", &crate::letters::letters()[..])];
        let options = ["capture", "--width", "100", "--height", "100", "--tick", "1"];
        let answer = answer(&Jumper, scene, &files, &options);
        assert_eq!(answer.json["ok"], true, "{}", answer.json);
        let decoder = png::Decoder::new(std::io::Cursor::new(answer.picture));
        let mut reader = decoder.read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut rgba).unwrap();
        // The middle of the cross is half a line down, and half a line is 12.5 pixels.
        let is_white = |x: usize, y: usize| rgba[(y * 100 + x) * 4] == 255;
        assert_eq!([is_white(50, 12), is_white(50, 50)], [true, false]);
    }

    #[test]
    fn capture_shows_the_smoke_that_the_rules_have() {
        for (start, is_seen) in [(0, true), (1, false)] {
            let scene = format!(
                r#"{{"format": 2, "seed": 1, "background": [1, 1, 1], "physics": {{"space": "3d"}},
                "sun": {{"direction": [0, 0, 1], "color": [0, 0, 0], "ambient": [0, 0, 0]}},
                "camera": {{"position": [0.25, 0.25, 5], "target": [0.25, 0.25, 0],
                           "projection": {{"kind": "orthographic", "height": 8}}}},
                "entities": [{{"id": "hero", "position": [0.25, 0.25, 0.25], "size": [9, 9, 1],
                    "color": [1, 1, 1], "smoke": {{"volume": 1000, "life": 9, "fill": 0.1,
                    "visibility": 0.1, "start": {start}}}}}]}}"#
            );
            let options = ["capture", "--width", "81", "--height", "81", "--tick", "1"];
            let answer = answer(&Jumper, &scene, &[], &options);
            assert_eq!(answer.json["ok"], true, "{}", answer.json);
            let decoder = png::Decoder::new(std::io::Cursor::new(answer.picture));
            let mut reader = decoder.read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            // The hero is not drawn: only its smoke, which is black without light.
            let middle = rgba[(40 * 81 + 40) * 4];
            assert_eq!((middle < 128, rgba[0]), (is_seen, 255), "{start}: {middle}");
        }
    }

    #[test]
    fn capture_shows_the_trail_of_what_falls() {
        // The hero falls a metre in five ticks, and its smoke stays still.
        let scene = |trail: bool| {
            format!(
                r#"{{"format": 2, "seed": 1, "background": [1, 1, 1],
                "camera": {{"position": [0, 0, 5], "target": [0, 0, 0],
                           "projection": {{"kind": "orthographic", "height": 1}}}},
                "physics": {{"space": "2d", "gravity": [0, -1000, 0]}},
                "effects": {{"dark": {{"count": 1000, "life": 0.05, "size": [0.3, 0.3], "trail": {trail},
                            "color": [[0, 0, 0], [0, 0, 0]], "opacity": [1, 1]}}}},
                "entities": [{{"id": "hero", "position": [0, 0, 0], "size": [0.1, 0.1, 0.1],
                              "color": [1, 1, 1], "physics": {{"motion": "dynamic"}},
                              "emitter": {{"effect": "dark"}}}}]}}"#
            )
        };
        for (trail, expected) in [(true, 0..10), (false, 255..256)] {
            let options = ["capture", "--width", "9", "--height", "9", "--tick", "5"];
            let answer = answer(&Jumper, &scene(trail), &[], &options);
            assert_eq!(answer.json["ok"], true, "{}", answer.json);
            let decoder = png::Decoder::new(std::io::Cursor::new(answer.picture));
            let mut reader = decoder.read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            assert!(expected.contains(&u32::from(rgba[40 * 4])), "{trail}: {}", rgba[40 * 4]);
        }
    }

    #[test]
    fn capture_shows_the_pieces_of_what_broke_and_run_says_it() {
        // The hero falls five centimetres in four ticks.
        let scene = |lasts: f32| {
            format!(
                r#"{{"format": 2, "seed": 1, "background": [1, 1, 1],
                "camera": {{"position": [0, 0, 5], "target": [0, 0, 0],
                           "projection": {{"kind": "orthographic", "height": 0.5}}}},
                "physics": {{"space": "3d", "gravity": [0, -120, 0]}},
                "entities": [{{"id": "floor", "position": [0, -1, 0], "size": [9, 1, 9],
                              "color": [1, 1, 1], "physics": {{"motion": "fixed"}}}},
                             {{"id": "hero", "position": [0, 0.05, 0], "size": [1, 1, 1],
                              "color": [0, 0, 0], "physics": {{"motion": "dynamic"}},
                              "breaks": {{"hit_speed": 0.5, "lasts": {lasts}}}}}]}}"#
            )
        };
        for (lasts, expected) in [(60.0, 0..60), (0.01, 255..256)] {
            let options = ["capture", "--width", "9", "--height", "9", "--tick", "8"];
            let answer = answer(&Jumper, &scene(lasts), &[], &options);
            assert_eq!(answer.json["ok"], true, "{}", answer.json);
            assert!(answer.json.to_string().contains("broke"), "{}", answer.json);
            let decoder = png::Decoder::new(std::io::Cursor::new(answer.picture));
            let mut reader = decoder.read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            assert!(expected.contains(&u32::from(rgba[40 * 4])), "{lasts}: {}", rgba[40 * 4]);
        }
    }

    #[test]
    fn capture_shows_what_is_around_the_things_of_the_scene() {
        let scene = |extra: &str, of_hero: &str| {
            format!(
                r#"{{"format": 2, "seed": 1, "background": [1, 1, 1], {extra},
                "sun": {{"direction": [0, 0, 1], "color": [0, 0, 0], "ambient": [0, 0, 0]}},
                "camera": {{"position": [0, 0, 5], "target": [0, 0, 0],
                           "projection": {{"kind": "orthographic", "height": 2}}}},
                "entities": [{{"id": "hero", "position": [0, 0, 0], "size": [9, 9, 1],
                              "color": [1, 1, 1]{of_hero}}}]}}"#
            )
        };
        let effect = |start: u32| format!(r#", "emitter": {{"effect": "dark", "start": {start}}}"#);
        let dark = r#""effects": {"dark": {"count": 1000, "life": 9, "once": true, "size": [9, 9],
                      "color": [[0.1, 0.1, 0.1], [0.1, 0.1, 0.1]], "opacity": [1, 1]}}"#;
        // A second entity behind the camera.
        let lamp = r#"}, {"id": "torch", "position": [0, 0, 20], "size": [1, 1, 1],
                      "color": [1, 1, 1], "lamp": {"color": [100, 100, 100], "reach": 100}"#
            .to_string();
        let nothing = "[0, 0, 0]";
        let dark_sky = format!(
            r#""sky": {{"top": {nothing}, "horizon": {nothing}, "ground": {nothing}}}, {dark}"#
        );
        for (extra, of_hero, expected) in [
            // The hero is not drawn: only what comes out of it, when it starts.
            (dark, effect(1), 85..95),
            (dark, effect(2), 255..256),
            (&dark_sky, effect(2), 0..1),
            (dark, lamp, 120..150),
            (r#""fog": {"visibility": 1000}"#, String::new(), 29..34),
            (r#""fog": {"visibility": 0.5}"#, String::new(), 255..256),
            (r#""fog": {"visibility": 0.5}, "look": {"exposure": 0}"#, String::new(), 0..1),
        ] {
            let options = ["capture", "--width", "8", "--height", "8", "--tick", "1"];
            let answer = answer(&Jumper, &scene(extra, &of_hero), &[], &options);
            assert_eq!(answer.json["ok"], true, "{}", answer.json);
            let decoder = png::Decoder::new(std::io::Cursor::new(answer.picture));
            let mut reader = decoder.read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            assert!(expected.contains(&u32::from(rgba[0])), "{extra}: {}", rgba[0]);
        }
    }

    #[test]
    fn what_matters_is_found_by_its_name_and_one_that_is_missing_is_said() {
        let warnings = |on: &str| {
            let mut scene: Value = serde_json::from_str(EMPTY_SCENE).unwrap();
            scene["look"] = json!({"focus": {"on": [on]}});
            scene["entities"] = json!([{"id": "hero", "position": [0, 0, 0], "size": [1, 1, 1],
                "color": [1, 1, 1]}]);
            let found = answer(&Bender, &scene.to_string(), &[], &["run"]).json;
            assert_eq!(found["ok"], true, "{found}");
            found["warnings"].as_array().cloned().unwrap_or_default()
        };
        assert!(warnings("hero").is_empty());
        let missing = warnings("nobody");
        assert!(missing[0].as_str().unwrap().contains("`nobody`"), "{missing:?}");
    }

    #[test]
    fn run_tells_what_is_wrong_in_the_physics_and_ends_as_it_would_without_it() {
        let boxes = ["one", "two"].map(|id| {
            json!({"id": id, "position": [0, 0, 0], "size": [1, 1, 1], "shape": "box",
                "color": [1, 1, 1], "physics": {"motion": "dynamic"}})
        });
        let mut scene: Value = serde_json::from_str(EMPTY_SCENE).unwrap();
        (scene["entities"], scene["physics"]) = (json!(boxes), json!({"space": "3d"}));
        let scene = scene.to_string();
        let without = answer(&Bender, &scene, &[], &["run"]).json;
        let found = answer(&Bender, &scene, &[], &["run", "--physics"]).json;
        assert!(without["data"]["physics"].is_null(), "{without}");
        let faults = &found["data"]["physics"];
        // Each one where it appears and, as nothing says which way is out, still a second later.
        assert_eq!(faults["faults_total"], 4, "{found}");
        assert_eq!(faults["faults"][0]["kind"], "starts_inside", "{found}");
        assert_eq!(faults["faults"][0]["entity"], "one", "{found}");
        assert_eq!(found["warnings"].as_array().unwrap().len(), 1, "{found}");
        for same in ["ok", "summary"] {
            assert_eq!(found[same], without[same], "{found}");
        }
        assert_eq!(found["data"]["hash"], without["data"]["hash"], "{found}");
    }
}
