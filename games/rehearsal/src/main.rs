//! Command line of the experiment.

#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    forja_cli::run(&rehearsal::Walk)
}
