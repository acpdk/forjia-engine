//! Command line of the walk.

#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    forja_cli::run(&paseo::Walk)
}
