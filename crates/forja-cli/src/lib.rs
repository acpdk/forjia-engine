//! The commands every game offers to an AI agent.
//!
//! A game is a Rust program whose `main` calls [`run`] with its rules. Every command prints one
//! JSON object with the fields `ok`, `summary`, `data`, `warnings` and `next`, and exits with 0
//! (ok), 1 (the check failed), 2 (bad input) or 3 (a graphics driver or a screen is missing).

#![forbid(unsafe_code)]

mod art;
mod commands;
#[cfg(test)]
#[path = "../../forja-assets/tests/common/mod.rs"]
mod common;
mod envelope;
mod files;
#[cfg(test)]
#[path = "../../forja-assets/tests/letters/mod.rs"]
mod letters;
mod listen;
mod measure;
mod models;
mod pace;
mod play;
mod report;
mod screen;
mod sound;

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

use clap::Parser;
use forja_core::Game;
use forja_platform::run_application;

/// Reads the command line, plays `game` as it asks and prints the answer.
pub fn run<G: Game>(game: &G) -> ExitCode {
    ExitCode::from(run_application(|arguments| answer(game, arguments)))
}

fn answer<G: Game>(game: &G, arguments: Vec<OsString>) -> u8 {
    let envelope = match commands::Cli::try_parse_from(arguments) {
        Ok(cli) => cli.execute(game),
        Err(error) if error.use_stderr() => envelope::Envelope::bad_usage(&error),
        Err(help) => {
            return print(&help.to_string(), 0);
        }
    };
    print(&envelope.to_json(), envelope.exit_code())
}

/// A reader that closed the output early gets the exit code of a failure, not a panic.
fn print(text: &str, code: u8) -> u8 {
    let mut output = io::stdout().lock();
    match writeln!(output, "{text}").and_then(|()| output.flush()) {
        Ok(()) => code,
        Err(_) => 1,
    }
}
