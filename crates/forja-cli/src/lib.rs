//! The commands every game offers to an AI agent.
//!
//! A game is a Rust program whose `main` calls [`run`] with its rules. Every command prints one
//! JSON object with the fields `ok`, `summary`, `data`, `warnings` and `next`, and exits with 0
//! (ok), 1 (the check failed), 2 (bad input) or 3 (a graphics driver or a screen is missing).
//!
//! With the feature `for_players` there are only `check` and `play`.

#![forbid(unsafe_code)]
// The linker leaves out what the commands that are missing used.
#![cfg_attr(feature = "for_players", allow(dead_code, unused_imports))]

#[cfg(not(target_arch = "wasm32"))]
mod ahead;
mod art;
#[cfg(not(target_arch = "wasm32"))]
mod bot;
mod colors;
mod commands;
#[cfg(test)]
#[path = "../../forja-assets/tests/common/mod.rs"]
mod common;
mod envelope;
mod faults;
mod files;
mod flat;
#[cfg(not(target_arch = "wasm32"))]
mod judge;
mod launch;
#[cfg(test)]
#[path = "../../forja-assets/tests/letters/mod.rs"]
mod letters;
mod levels;
#[cfg(not(target_arch = "wasm32"))]
mod listen;
#[cfg(test)]
mod manual;
#[cfg(not(target_arch = "wasm32"))]
mod measure;
mod menu;
mod models;
#[cfg(not(target_arch = "wasm32"))]
mod motion;
#[cfg(not(target_arch = "wasm32"))]
mod network;
#[cfg(feature = "online")]
mod online;
mod orders;
mod pace;
#[cfg(target_arch = "wasm32")]
mod page_capture;
mod play;
#[cfg(not(target_arch = "wasm32"))]
mod pointed;
#[cfg(not(target_arch = "wasm32"))]
mod prepare_light;
#[cfg(not(target_arch = "wasm32"))]
mod pretend;
mod promises;
#[cfg_attr(target_arch = "wasm32", allow(dead_code, reason = "a browser chooses its rate"))]
mod quality;
#[cfg_attr(target_arch = "wasm32", allow(dead_code, reason = "a browser writes no files"))]
mod recorder;
#[cfg(not(target_arch = "wasm32"))]
mod rehearse;
mod report;
#[cfg_attr(target_arch = "wasm32", allow(dead_code, reason = "a browser never enlarges"))]
mod resolution;
mod save;
#[cfg_attr(target_arch = "wasm32", path = "page_screen.rs")]
mod screen;
#[cfg(all(feature = "online", not(target_arch = "wasm32")))]
mod serve;
mod sound;
#[cfg(not(target_arch = "wasm32"))]
mod sound_analysis;
#[cfg_attr(target_arch = "wasm32", path = "page_speaking.rs")]
mod speaking;
mod table;
mod times;
mod value_at;
#[cfg(all(feature = "online", not(target_arch = "wasm32")))]
mod world_file;

#[cfg(not(target_arch = "wasm32"))]
use std::io::{self, Write};
use std::process::ExitCode;

use clap::Parser;
use forja_core::Game;
#[cfg(not(target_arch = "wasm32"))]
use forja_platform::run_application;

/// Reads the command line, plays `game` as it asks and prints the answer.
///
/// Without arguments it uses the ones of `arguments.txt`, a line for each, in the folder of the
/// program, and that folder becomes the current one: a person opens a packed game that way.
///
/// In a browser it takes them from the address of the page, or from the `arguments.txt` of the
/// package, and gives the answer to the page after this function has returned.
#[cfg(not(target_arch = "wasm32"))]
pub fn run<G: Game>(game: &'static G) -> ExitCode {
    ExitCode::from(run_application(|| answer(game)))
}

#[cfg(not(target_arch = "wasm32"))]
fn answer<G: Game>(game: &G) -> u8 {
    let envelope = match commands::Cli::try_parse_from(launch::command_line()) {
        Ok(cli) => cli.execute(game),
        Err(error) if error.use_stderr() => envelope::Envelope::bad_usage(&error),
        Err(help) => {
            return print(&help.to_string(), 0);
        }
    };
    print(&envelope.to_json(), envelope.exit_code())
}

/// Reads the command line, plays `game` as it asks and gives the answer to the page, which is after
/// this function has returned: the page only lives while nobody holds its thread.
#[cfg(target_arch = "wasm32")]
pub fn run<G: Game>(game: &'static G) -> ExitCode {
    use forja_platform::page;

    // Nothing catches a panic here, so its answer is the last thing that the game does.
    std::panic::set_hook(Box::new(|panic| {
        page::warn(&panic.to_string());
        let failure = envelope::Envelope::panicked(panic.payload());
        page::answer(&failure.to_json(), failure.exit_code());
    }));
    page::start(async move {
        let answer = match launch::bring_files().await {
            Err(failure) => failure,
            Ok(()) => match commands::Cli::try_parse_from(launch::command_line()) {
                Ok(cli) => cli.answer(game).await,
                Err(error) => envelope::Envelope::bad_usage(&error),
            },
        };
        page::answer(&answer.to_json(), answer.exit_code());
    });
    ExitCode::SUCCESS
}

/// A reader that closed the output early gets the exit code of a failure, not a panic.
#[cfg(not(target_arch = "wasm32"))]
fn print(text: &str, code: u8) -> u8 {
    let mut output = io::stdout().lock();
    match writeln!(output, "{text}").and_then(|()| output.flush()) {
        Ok(()) => code,
        Err(_) => 1,
    }
}
