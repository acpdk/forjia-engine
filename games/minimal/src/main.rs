//! Command line of the minimal game.

fn main() -> std::process::ExitCode {
    forja_cli::run(&minimal::Collector)
}
