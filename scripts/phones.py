"""What the packages and the tests of every phone have in common."""

import json
import shutil
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CODE = shutil.ignore_patterns("src", "tests", "Cargo.toml", "*.md")


def run(*command, **options):
    return subprocess.run([str(part) for part in command], check=True, cwd=ROOT, **options)


def built_program(game, target, link_arguments, environment, settings=()):
    """Builds the final version of `game` for `target`, and says where it is. `settings`
    are options of Cargo that change what it is made of."""
    command = ["cargo", "rustc", "-p", game, "--bin", game, "--target", target, "--release"]
    command += settings or ["--locked"]
    built = run(*command, "--message-format=json-render-diagnostics", "--",
                *(f"-Clink-arg={it}" for it in link_arguments), env=environment, stdout=subprocess.PIPE)
    programs = [json.loads(line).get("executable") for line in built.stdout.splitlines()]
    return Path([program for program in programs if program][-1])


def source_of(crate):
    """The folder with the code of a dependency, of the version in use."""
    metadata = run("cargo", "metadata", "--format-version=1", "--locked", stdout=subprocess.PIPE)
    packages = json.loads(metadata.stdout)["packages"]
    return next(Path(it["manifest_path"]).parent for it in packages if it["name"] == crate)


def copy_game(game, arguments, folder):
    """The files of the game without its code, and its command line, one argument by line."""
    shutil.copytree(ROOT / "games" / game, folder, ignore=CODE)
    (folder / "arguments.txt").write_text("".join(f"{it}\n" for it in arguments))


def problem_of(answer):
    """What is wrong with what the minimal game answered, or nothing. It was hidden once."""
    if not (answer and answer["ok"] and answer["data"]["frames_shown"] > 0):
        return "the game did not play"
    data = answer["data"]
    if not data["state"]["coins"]:
        return "the finger did not reach the first coin"
    if data["pauses"] != 1:
        return "the game did not stop while something else was in front"
    if not (data["sound"] and data["sound"]["slowest_mix_ms"] > 0):
        return "the speakers never asked for sound"
    return None
