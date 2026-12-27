//! Command line of the minimal game.

#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    forja_cli::run(&minimal::Collector)
}
