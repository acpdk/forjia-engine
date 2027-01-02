"""Checks that a final game tells players nothing that only serves to make it.

    python3 scripts/check_published.py

It builds the starter as `package_*.py` do, and looks at its program. It needs what a final build needs.
"""

import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import published

GAME = published.ENGINE / "games/starter"
SCENE = GAME / "scenes/main.json"
# A folder of its own: these flags would make the other final builds compile everything again.
TARGET = published.ENGINE / "target/published"


def build():
    command = ["cargo", "build", "--release", "--locked", "-p", GAME.name, "--target-dir", TARGET,
               "--message-format=json-render-diagnostics", *published.cargo_options(GAME)]
    done = subprocess.run(command, cwd=published.ENGINE, check=True, stdout=subprocess.PIPE)
    programs = [json.loads(line).get("executable") for line in done.stdout.splitlines()]
    return Path(next(program for program in programs if program))


def answer(program, *arguments):
    done = subprocess.run([program, *arguments], stdout=subprocess.PIPE, text=True)
    return done.returncode, json.loads(done.stdout)


def main():
    program = build()
    content = program.read_bytes()
    found = [folder for folder in published.hidden_folders(GAME, published.ENGINE) if folder.encode() in content]
    if found:
        sys.exit(f"the program tells {found}")
    if b"crates/forja-render/src/" not in content:
        sys.exit("a panic would no longer say its file")
    said = subprocess.run([program, "--help"], check=True, stdout=subprocess.PIPE, text=True).stdout
    commands = re.findall(r"^  (\w[\w-]*)", said.split("Commands:")[1].split("Options:")[0], re.MULTILINE)
    if set(commands) != {"check", "play", "help"}:
        sys.exit(f"these are its commands: {commands}")
    with tempfile.TemporaryDirectory() as folder:
        package = Path(folder) / "game"
        shutil.copytree(GAME, package, ignore=published.left_out([]))
        published.quiet_files(package)
        code, said = answer(program, "check", package / SCENE.relative_to(GAME))
        if code != 0:
            sys.exit(f"the package does not work: {said}")
    print("the final program tells no folder and has no command to make games")


if __name__ == "__main__":
    main()
