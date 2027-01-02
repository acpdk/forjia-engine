"""Builds a game into a folder that any web server gives to a browser.

    python3 scripts/package_web.py games/GAME --out FOLDER [--debug] \\
        -- play scenes/arena.json --bindings bindings.json

The first argument is the folder of the game, in this workspace or in a project of its own. It goes in
the package without its code or, without --debug, what only serves to make it (`published.py`). What follows `--` is the command line of the game, with each file as an
argument of its own: `--sounds FILE`, not `--sounds=FILE`. FOLDER is replaced if this script made it.

It needs `rustup target add wasm32-unknown-unknown`, and `wasm-bindgen` of the version in Cargo.lock:
`cargo install wasm-bindgen-cli --locked --version VERSION`.
"""

import argparse
import html
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import published

ENGINE = Path(__file__).resolve().parent.parent
TARGET = "wasm32-unknown-unknown"
# As much as the main thread of a program has on Linux; a browser would give 1 MB.
STACK_BYTES = 8 * 1024 * 1024
# What tells a package of this script from a folder with something else.
MARK = "speakers.js"


def output(*command, **options):
    command = [str(part) for part in command]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, **options).stdout


def find_package(folder):
    """The Cargo package in `folder`, the versions of the crates that it is locked to, and the folder
    of the engine that it uses, which is not always this one, and the one for what is built."""
    manifest = folder.resolve() / "Cargo.toml"
    command = ["cargo", "metadata", "--format-version=1", "--locked", "--manifest-path", manifest]
    found = json.loads(output(*command))
    packages = found["packages"]
    commands = next(it for it in packages if it["name"] == "forja-cli")
    game = next(it for it in packages if Path(it["manifest_path"]) == manifest)
    versions = {it["name"]: it["version"] for it in packages}
    return game["name"], versions, Path(commands["manifest_path"]).parents[2], found["target_directory"]


def check_tool(version):
    """Both halves of wasm-bindgen, the crate and the program, must be of the same version."""
    try:
        found = output("wasm-bindgen", "--version").split()[-1]
    except FileNotFoundError:
        found = None
    if found != version:
        sys.exit(f"wasm-bindgen {version} is needed, not {found}; run\n"
                 f"    cargo install wasm-bindgen-cli --locked --version {version}")


def build(name, folder, debug, options=(), kind="bin", target=None):
    """The program of a package, whose Cargo project is in `folder`."""
    flags = f"CARGO_TARGET_{TARGET.replace('-', '_').upper()}_RUSTFLAGS"
    # wasm-bindgen reads what `strip` would take away, and takes away the names itself.
    environment = os.environ | {flags: f"-Clink-arg=-zstack-size={STACK_BYTES}",
                                "CARGO_PROFILE_RELEASE_STRIP": "false"}
    command = ["cargo", "build", "-p", name, "--target", TARGET, "--locked"]
    command += [*options, *(["--target-dir", target] if target else [])]
    command += ["--message-format=json-render-diagnostics"] + ([] if debug else ["--release"])
    lines = output(*command, cwd=folder, env=environment).splitlines()
    artifacts = [it for it in map(json.loads, lines) if it["reason"] == "compiler-artifact"]
    files = [file for it in artifacts if kind in it["target"]["kind"] for file in it["filenames"]]
    return next(file for file in files if file.endswith(".wasm"))


def bind(program, out, name, debug):
    """Writes `name.js` and `name_bg.wasm`, which a page or one of its threads can load."""
    names = ["--keep-debug"] if debug else ["--remove-name-section", "--remove-producers-section"]
    output("wasm-bindgen", program, "--target", "web", "--no-typescript", *names, "--out-dir", out,
           "--out-name", name)


def package(options, name, engine, program, station):
    out = options.out
    if out.exists():
        if any(out.iterdir()) and not (out / MARK).exists():
            sys.exit(f"{out} has something else; choose a new folder")
        shutil.rmtree(out)
    files = out / "files"
    shutil.copytree(options.game, files, ignore=published.left_out(options.arguments, not options.debug))
    if not options.debug:
        published.quiet_files(files)
    (files / "arguments.txt").write_text("".join(f"{it}\n" for it in options.arguments))
    listed = sorted(it.relative_to(files).as_posix() for it in files.rglob("*") if it.is_file())
    (out / "files.json").write_text(json.dumps(listed))
    page = (ENGINE / "web/index.html").read_text()
    (out / "index.html").write_text(page.replace("GAME_NAME", html.escape(name)))
    for file in (MARK, "text.js"):
        shutil.copy(engine / "web" / file, out / file)
    bind(program, out, "game", options.debug)
    bind(station, out, "station", options.debug)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("game", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--debug", action="store_true", help="build sooner a slower and larger game, with every command")
    parser.add_argument("arguments", nargs="+", help="command line of the game")
    options = parser.parse_args()
    name, versions, engine, target = find_package(options.game)
    check_tool(versions["wasm-bindgen"])
    for_players, without_paths = (
        [] if options.debug else published.cargo_options(options.game, engine, whole) for whole in (True, False))
    program = build(name, options.game, options.debug, for_players)
    # The game and the thread of its speakers only understand each other with the same engine.
    station = build("forja-station", engine, options.debug, without_paths, "cdylib", target)
    for file in [] if options.debug else [program, station]:
        published.warn_of_folders(file, options.game, engine)
    package(options, name, engine, program, station)
    print(options.out)


if __name__ == "__main__":
    main()
