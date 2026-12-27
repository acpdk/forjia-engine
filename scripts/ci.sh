#!/usr/bin/env sh
# The checks of each CI level. Usage: sh scripts/ci.sh fast|full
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
*)
    echo "usage: sh scripts/ci.sh fast|full" >&2
    exit 2
    ;;
esac
