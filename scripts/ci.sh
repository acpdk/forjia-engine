#!/usr/bin/env sh
# The checks of each CI level. Usage: sh scripts/ci.sh fast|full|wheel
set -eu
cd "$(dirname "$0")/.."

case "${1:-}" in
fast)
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
*)
    echo "usage: sh scripts/ci.sh fast|full|wheel" >&2
    exit 2
    ;;
esac
