#!/usr/bin/env sh
# The checks of each CI level. Usage: sh scripts/ci.sh fast|full|final|work|wheel|native|cross|android|ios|web|crates
# `native`, `android` and `web` leave the scenes that `check_pictures.py` compares in `target/pictures/`.
set -eu
cd "$(dirname "$0")/.."

case "${1:-}" in
fast)
    python3 scripts/test_checks.py
    python3 scripts/check_repository.py
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo clippy -p forja-cli --features for_players --locked -- -D warnings
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
    cargo test --workspace --locked
    xvfb-run -a cargo test -p forja-cli --test drawing --locked -- --ignored
    xvfb-run -a cargo test -p minimal --test window --locked -- --ignored
    xvfb-run -a cargo test -p together --test window --locked -- --ignored
    ;;
full)
    # Everything without the slow link of a final build, and then every game as players get it.
    cargo test --workspace --profile optimized --locked
    set --
    for game in games/*/; do
        set -- "$@" --package "$(basename "$game")"
    done
    cargo test "$@" --release --locked --test "*"
    ;;
final)
    # Every test in a final build, and one as players get it: over 20 minutes of compiling, so only
    # every night.
    cargo test --workspace --release --locked
    python3 scripts/check_published.py
    ;;
work)
    # Whether pictures are more work than in `main`. In a pull request on GitHub, HEAD is its merge with `main`.
    python3 scripts/compare_work.py
    ;;
wheel)
    # Needs Linux with the uinput module, and sudo.
    program=$(cargo test -p forja-platform --test wheel_motor --locked --no-run --message-format=json |
        sed -n 's/.*"executable":"\([^"]*wheel_motor[^"]*\)".*/\1/p')
    sudo python3 scripts/wheel_motor.py "$program" --ignored
    ;;
native)
    # Every test that needs no screen, on the system that runs it.
    case "$(uname -s)" in
    MINGW* | MSYS*) python3 scripts/test_together.py ;;
    *) cargo test --workspace --locked ;;
    esac
    python3 scripts/check_pictures.py draw target/pictures/this
    ;;
cross)
    # To check does not link, so SDL is not compiled, which would need the C tools of each system.
    export DOCS_RS=1
    for target in aarch64-linux-android aarch64-apple-ios aarch64-pc-windows-msvc x86_64-apple-darwin; do
        rustup target add "$target"
        # The encryption of forja-connect is C, and needs the tools of each system: `native` compiles it.
        cargo check --workspace --exclude forja-connect --exclude together --exclude crowd --target "$target" --locked
    done
    ;;
android)
    # Needs the Android SDK and NDK, a JDK and an Android x86-64 that `adb` reaches.
    rustup target add x86_64-linux-android
    package=$(mktemp -d)/minimal.apk
    # The guard catches a player who only goes right at tick 4387.
    python3 scripts/package_android.py minimal --id engine.forja.minimal --out "$package" \
        --target x86_64-linux-android --debug \
        -- play scenes/arena.json --bindings bindings.json --sounds sounds.json --ticks 4200
    python3 scripts/play_android.py "$package"
    python3 scripts/draw_android.py target/pictures/android
    ;;
ios)
    # Needs a Mac with Xcode, CMake and a simulated iPhone.
    rustup target add aarch64-apple-ios-sim
    package=$(mktemp -d)/minimal.app
    python3 scripts/package_ios.py minimal --id engine.forja.minimal --out "$package" \
        --target aarch64-apple-ios-sim \
        -- play scenes/arena.json --bindings bindings.json --sounds sounds.json
    python3 scripts/play_ios.py "$package"
    package=$(mktemp -d)/starter.app
    python3 scripts/package_ios.py starter --id engine.forja.starter --out "$package" \
        --target aarch64-apple-ios-sim --every-command -- --help
    python3 scripts/draw_ios.py "$package" target/pictures/iphone
    # Nothing plays the one for real phones.
    package=$(mktemp -d)/minimal.app
    rustup target add aarch64-apple-ios
    python3 scripts/package_ios.py minimal --id engine.forja.minimal --out "$package" \
        -- play scenes/arena.json --bindings bindings.json
    ;;
web)
    # Needs Chrome, the `wasm-bindgen` program of the version in Cargo.lock and what `fast` needs.
    target=wasm32-unknown-unknown
    rustup target add "$target"
    cargo clippy -p minimal -p lift -p forja-cli -p forja-platform -p forja-render -p forja-files -p forja-station \
        -p forja-connect -p together --target "$target" --locked -- -D warnings
    # The driver that Chrome brings also reads the compressed textures of phones.
    # One test at a time: with several devices open at once it sometimes ends the program.
    chrome=${CHROME:-$(command -v google-chrome || command -v chromium)}
    VK_DRIVER_FILES="$(dirname "$(readlink -f "$chrome")")/vk_swiftshader_icd.json" \
        cargo test -p forja-render --lib --locked squeeze -- --include-ignored --test-threads 1
    python3 scripts/check_web.py target/pictures
    # The echo of a room and the side of a sound, as WebAssembly.
    rustup target add wasm32-wasip1
    CARGO_TARGET_WASM32_WASIP1_RUNNER="node $PWD/scripts/run_wasm.mjs" \
        cargo test -p forja-audio --lib --target wasm32-wasip1 --locked -- the_same_bits_everywhere
    ;;
crates)
    # Needs cargo-deny and cargo-machete, and the network for the list of vulnerabilities.
    cargo deny --locked check
    cargo machete
    ;;
*)
    echo "usage: sh scripts/ci.sh fast|full|final|work|wheel|native|cross|android|ios|web|crates" >&2
    exit 2
    ;;
esac
