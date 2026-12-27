#!/usr/bin/env sh
# The checks of each CI level. Usage: sh scripts/ci.sh fast|full|wheel|native|cross|crates
set -eu
cd "$(dirname "$0")/.."

case "${1:-}" in
fast)
    python3 scripts/test_checks.py
    python3 scripts/check_repository.py
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
    cargo test --workspace --locked
    xvfb-run -a cargo test -p minimal --test window --locked -- --ignored
    ;;
full)
    cargo test --workspace --release --locked
    ;;
wheel)
    # Needs Linux with the uinput module, and sudo.
    program=$(cargo test -p forja-platform --test wheel_motor --locked --no-run --message-format=json |
        sed -n 's/.*"executable":"\([^"]*wheel_motor[^"]*\)".*/\1/p')
    sudo python3 scripts/wheel_motor.py "$program" --ignored
    ;;
native)
    # Every test that needs no screen, on the system that runs it.
    cargo test --workspace --locked
    ;;
cross)
    # SDL needs the C tools of each system, so what links it is left out: two crates and the games.
    set -- --exclude forja-platform --exclude forja-cli
    for game in games/*/; do
        set -- "$@" --exclude "$(basename "$game")"
    done
    for target in aarch64-linux-android aarch64-apple-ios aarch64-pc-windows-msvc x86_64-apple-darwin; do
        rustup target add "$target"
        cargo check --workspace "$@" --target "$target" --locked
    done
    ;;
crates)
    # Needs cargo-deny and cargo-machete, and the network for the list of vulnerabilities.
    cargo deny --locked check
    cargo machete
    ;;
*)
    echo "usage: sh scripts/ci.sh fast|full|wheel|native|cross|crates" >&2
    exit 2
    ;;
esac
