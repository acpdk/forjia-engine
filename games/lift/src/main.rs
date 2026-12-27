//! Command line of the lift game.

#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    forja_cli::run(&lift::Climber)
}
