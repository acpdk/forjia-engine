//! The game of the trials, with every command of the engine.

#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    forja_cli::run(&eyes::Walks)
}
