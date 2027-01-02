//! Command line of the example.

#![forbid(unsafe_code)]

fn main() -> std::process::ExitCode {
    forja_cli::run(&together::Example)
}
