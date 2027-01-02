#![cfg_attr(target_arch = "wasm32", allow(dead_code, reason = "a browser writes no files"))]

use std::path::{Path, PathBuf};

use clap::Args;
use forja_core::{Game, Replay, Simulation};
use forja_schema::InputLog;
use serde_json::{Value, json};

use crate::commands::Files;
use crate::envelope::Envelope;
use crate::files::{check_output_path, read_text, write_text};
use crate::levels::LevelFiles;

/// The saved game that a command goes on from.
#[derive(Args, Default)]
pub(crate) struct SavedGame {
    /// Go on from this file of `save` instead of the start; tick 0 of the inputs is its next tick
    #[arg(long)]
    from: Option<String>,
}

impl SavedGame {
    pub(crate) fn replay<'a, G: Game>(
        &self,
        game: &'a G,
        levels: &'a LevelFiles,
        inputs: &'a InputLog,
    ) -> Result<Replay<'a, G>, Envelope> {
        Ok(Replay::of(self.simulation(game, levels)?, inputs))
    }

    /// A play that is already at `tick`, or where the game or the inputs end before it.
    pub(crate) fn replay_until<'a, G: Game>(
        &self,
        game: &'a G,
        levels: &'a LevelFiles,
        inputs: &'a InputLog,
        tick: u64,
    ) -> Result<Replay<'a, G>, Envelope> {
        let mut replay = self.replay(game, levels, inputs)?;
        let first = replay.world().ticks_played();
        if tick < first {
            let summary = format!("tick {tick} is before the saved game, which is at tick {first}");
            return Err(Envelope::bad_input(summary, Value::Null).with_next(
                "Give --tick counted from the start of the game, or leave out --from.",
            ));
        }
        replay.run_until(tick);
        Ok(replay)
    }

    pub(crate) fn simulation<'a, G: Game>(
        &self,
        game: &'a G,
        levels: &'a LevelFiles,
    ) -> Result<Simulation<'a, G>, Envelope> {
        match &self.from {
            None => Ok(Simulation::new(game, levels.levels())),
            Some(path) => Simulation::resume(game, levels.levels(), &read_text(path)?)
                .map_err(|found| Envelope::bad_file(path, &found)),
        }
    }
}

#[derive(Args)]
pub(crate) struct SaveOptions {
    #[command(flatten)]
    files: Files,
    /// Save at this tick instead of the end of the input log
    #[arg(long)]
    tick: Option<u64>,
    /// File to write, ending in .json; replaced when it exists
    #[arg(long)]
    out: PathBuf,
}

/// Plays until a tick and saves the game.
pub(crate) fn save<G: Game>(game: &G, options: &SaveOptions) -> Result<Envelope, Envelope> {
    let SaveOptions { files, tick, out } = options;
    check_output_path(out, "json")?;
    let (levels, inputs) = files.read(game)?;
    refuse_to_replace([&files.inputs], &levels, out)?;
    let replay = files.from.replay_until(game, &levels, &inputs, tick.unwrap_or(u64::MAX))?;
    let text = replay
        .world()
        .save()
        .map_err(|error| Envelope::check_failed(error.to_string(), Value::Null))?;
    write_text(out, &text)?;
    let reached = replay.world().ticks_played();
    let data = json!({ "file": out.display().to_string(), "tick": reached, "bytes": text.len() });
    let envelope = Envelope::success(format!("Saved the game at tick {reached}"), data)
        .with_next("Give the file to --from, with inputs that start at the next tick.");
    Ok(if tick.is_some_and(|tick| reached < tick) {
        envelope.with_warning("the game or the input log ended before that tick".to_string())
    } else {
        envelope
    })
}

/// The scenes and the other files that a command reads are JSON too, and losing them is easy.
pub(crate) fn refuse_to_replace<'a>(
    others: impl IntoIterator<Item = &'a String>,
    levels: &LevelFiles,
    out: &Path,
) -> Result<(), Envelope> {
    let Ok(out) = out.canonicalize() else { return Ok(()) };
    let same = |path: &String| Path::new(path).canonicalize().is_ok_and(|path| path == out);
    let mut read = levels.scenes().map(|(file, _)| file).chain(others.into_iter().cloned());
    match read.find(same) {
        None => Ok(()),
        Some(path) => {
            let summary = format!("--out would replace {path}, which this command reads");
            Err(Envelope::bad_input(summary, Value::Null))
        }
    }
}
