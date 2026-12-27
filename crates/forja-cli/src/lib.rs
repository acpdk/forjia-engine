//! The commands every game offers to an AI agent.
//!
//! A game is a Rust program whose `main` calls [`run`] with its rules. Every command prints one
//! JSON object with the fields `ok`, `summary`, `data`, `warnings` and `next`, and exits with 0
//! (ok), 1 (the check failed), 2 (bad input) or 3 (a graphics driver is missing).

mod commands;
mod envelope;
mod files;

use std::process::ExitCode;

use clap::Parser;
use forja_core::Game;

/// Reads the command line, plays `game` as it asks and prints the answer.
pub fn run<G: Game>(game: &G) -> ExitCode {
    let envelope = match commands::Cli::try_parse() {
        Ok(cli) => cli.execute(game),
        Err(error) if error.use_stderr() => envelope::Envelope::bad_usage(&error),
        Err(help) => {
            print!("{help}");
            return ExitCode::SUCCESS;
        }
    };
    println!("{}", envelope.to_json());
    envelope.exit_code()
}
