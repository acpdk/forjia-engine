"""Builds a game into a folder that any web server gives to a browser.

    python3 scripts/package_web.py games/GAME --out FOLDER [--debug] \\
        -- play scenes/arena.json --bindings bindings.json

The first argument is the folder of the game, in this workspace or in a project of its own. It goes in
the package without its code. What follows `--` is the command line of the game, with each file as an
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

ENGINE = Path(__file__).resolve().parent.parent
TARGET = "wasm32-unknown-unknown"
CODE = shutil.ignore_patterns("src", "tests", "target", "Cargo.*", "*.md", ".*")
# As much as the main thread of a program has on Linux; a browser would give 1 MB.
STACK_BYTES = 8 * 1024 * 1024
# What tells a package of this script from a folder with something else.
MARK = "speakers.js"


def output(*command, **options):
    command = [str(part) for part in command]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, **options).stdout


def find_package(folder):
    """The Cargo package in `folder`, and the versions of the crates that it is locked to."""
    manifest = folder.resolve() / "Cargo.toml"
    command = ["cargo", "metadata", "--format-version=1", "--locked", "--manifest-path", manifest]
    packages = json.loads(output(*command))["packages"]
    game = next(it for it in packages if Path(it["manifest_path"]) == manifest)
    return game["name"], {it["name"]: it["version"] for it in packages}


def check_tool(version):
    """Both halves of wasm-bindgen, the crate and the program, must be of the same version."""
    try:
        found = output("wasm-bindgen", "--version").split()[-1]
    except FileNotFoundError:
        found = None
    if found != version:
        sys.exit(f"wasm-bindgen {version} is needed, not {found}; run\n"
                 f"    cargo install wasm-bindgen-cli --locked --version {version}")


def build(name, folder, debug):
    flags = f"CARGO_TARGET_{TARGET.replace('-', '_').upper()}_RUSTFLAGS"
    # wasm-bindgen reads what `strip` would take away, and takes away the names itself.
    environment = os.environ | {flags: f"-Clink-arg=-zstack-size={STACK_BYTES}",
                                "CARGO_PROFILE_RELEASE_STRIP": "false"}
    command = ["cargo", "build", "-p", name, "--bins", "--target", TARGET, "--locked"]
    command += ["--message-format=json-render-diagnostics"] + ([] if debug else ["--release"])
    lines = output(*command, cwd=folder, env=environment).splitlines()
    artifacts = [it for it in map(json.loads, lines) if it["reason"] == "compiler-artifact"]
    files = [file for it in artifacts if "bin" in it["target"]["kind"] for file in it["filenames"]]
    return next(file for file in files if file.endswith(".wasm"))


def package(options, name, program):
    out = options.out
    if out.exists():
        if any(out.iterdir()) and not (out / MARK).exists():
            sys.exit(f"{out} has something else; choose a new folder")
        shutil.rmtree(out)
    files = out / "files"
    shutil.copytree(options.game, files, ignore=CODE)
    (files / "arguments.txt").write_text("".join(f"{it}\n" for it in options.arguments))
    listed = sorted(it.relative_to(files).as_posix() for it in files.rglob("*") if it.is_file())
    (out / "files.json").write_text(json.dumps(listed))
    page = (ENGINE / "web/index.html").read_text()
    (out / "index.html").write_text(page.replace("GAME_NAME", html.escape(name)))
    shutil.copy(ENGINE / "web/speakers.js", out / MARK)
    names = ["--keep-debug"] if options.debug else ["--remove-name-section", "--remove-producers-section"]
    output("wasm-bindgen", program, "--target", "web", "--no-typescript", *names, "--out-dir",
           out, "--out-name", "game")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("game", type=Path)
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--debug", action="store_true", help="build sooner a slower and larger game")
    parser.add_argument("arguments", nargs="+", help="command line of the game")
    options = parser.parse_args()
    name, versions = find_package(options.game)
    check_tool(versions["wasm-bindgen"])
    package(options, name, build(name, options.game, options.debug))
    print(options.out)


if __name__ == "__main__":
    main()
