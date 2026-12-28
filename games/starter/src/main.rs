//! Command line of the game.

#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    forja_cli::run(&rules::Rules)
}
