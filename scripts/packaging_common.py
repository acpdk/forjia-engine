"""What the packages for every phone have in common."""

import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CODE = shutil.ignore_patterns("src", "tests", "Cargo.toml", "*.md")


def run(*command, **options):
    return subprocess.run([str(part) for part in command], check=True, cwd=ROOT, **options)


def built_program(game, target, link_arguments, environment):
    """Builds the final version of `game` for `target`, and says where it is."""
    command = ["cargo", "rustc", "-p", game, "--bin", game, "--target", target, "--release", "--locked"]
    built = run(*command, "--message-format=json-render-diagnostics", "--",
                *(f"-Clink-arg={it}" for it in link_arguments), env=environment, stdout=subprocess.PIPE)
    programs = [json.loads(line).get("executable") for line in built.stdout.splitlines()]
    return Path([program for program in programs if program][-1])


def copy_game(game, arguments, folder):
    """The files of the game without its code, and its command line, one argument by line."""
    shutil.copytree(ROOT / "games" / game, folder, ignore=CODE)
    (folder / "arguments.txt").write_text("".join(f"{it}\n" for it in arguments))
