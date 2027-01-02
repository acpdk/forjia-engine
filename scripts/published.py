"""What a game that is given to players keeps to itself.

    python3 scripts/published.py options GAME    the options of `cargo build --release`, as a list in JSON
    python3 scripts/published.py files FOLDER    makes the materials in FOLDER, a copy, hard to read

The program goes without the folders of the computer that built it and without the commands that only
serve to make a game. A panic still says its file and line. The materials (`.wgsl`) go without comments
and without the names that only they use. The packages of `package_*.py` have all of it.
"""

import json
import os
import re
import shutil
import sys
from pathlib import Path

ENGINE = Path(__file__).resolve().parent.parent
FEATURE = "forja-cli/for_players"
# What only serves to make the game. Hidden files may have keys.
NOT_FOR_PLAYERS = ("src", "tests", "target", "Cargo.*", "*.md", ".*", "inputs", "promises.json")
TOKEN = re.compile(r"//[^\n]*|/\*|\s+|[A-Za-z_]\w*|[0-9][\w.]*|.", re.DOTALL)
NAME = re.compile(r"[A-Za-z_]\w*")
# Parts of a vector and of what some functions of WGSL give.
PARTS = re.compile(r"[xyzw]{1,4}|[rgba]{1,4}|fract|whole|exp|old_value|exchanged")
DECLARED = re.compile(r"\b(?:fn|let|const|struct|alias|var(?:<\w+>)?)\s+([A-Za-z_]\w*)|([A-Za-z_]\w*)\s*:")
CALLABLE = re.compile(r"\b(?:fn|struct|alias)\s+([A-Za-z_]\w*)")
CALLED = re.compile(r"([A-Za-z_]\w*)\s*[(<]")


def hidden_folders(game, engine):
    """The folders whose path a program would tell, each with what it says in its place. The compiler
    takes the last one that fits."""
    home = Path.home()
    cargo = Path(os.environ.get("CARGO_HOME") or home / ".cargo")
    folders = {home: "home", cargo: "cargo", Path(engine).resolve(): "engine", Path(game).resolve(): "game"}
    return {str(folder): name for folder, name in folders.items()}


def cargo_options(game, engine=ENGINE, for_players=True):
    """The options of Cargo that build `game`, whose folder it is, for players."""
    flags = [f"--remap-path-prefix={folder}={name}" for folder, name in hidden_folders(game, engine).items()]
    # They are added to the flags of each system, which a variable or `build.rustflags` would replace.
    options = ["--config", f"target.'cfg(all())'.rustflags={json.dumps(flags, ensure_ascii=False)}"]
    return options + (["--features", FEATURE] if for_players else [])


def left_out(arguments, for_players=True):
    """What `shutil.copytree` leaves out of a package, but for what its command line names."""
    named = {part for argument in arguments for part in Path(argument).parts}
    names = NOT_FOR_PLAYERS if for_players else NOT_FOR_PLAYERS[:-2]
    return shutil.ignore_patterns(*(name for name in names if name not in named))


def tokens_of(source):
    """The words and signs of WGSL, where a comment is a space. Lines still end where they ended,
    because the engine finds the function `light` at the beginning of one."""
    at, found = 0, []
    while at < len(source):
        text = TOKEN.match(source, at)[0]
        at += len(text)
        if text == "/*":
            depth = 1
            while depth and (mark := re.compile(r"/\*|\*/").search(source, at)):
                depth += 1 if mark[0] == "/*" else -1
                at = mark.end()
            text = " "
        elif text.startswith("//"):
            text = " "
        if text.isspace():
            text = "\n" if "\n" in text else " "
            if found and found[-1].isspace():
                text = max(text, found.pop(), key=lambda it: it == "\n")
        found.append(text)
    return found


def quiet_material(source, known):
    """`source` without comments nor the names that are its own. `known` are those of others."""
    tokens = tokens_of(source)
    text = "".join(tokens)
    declared = [first or second for first, second in DECLARED.findall(text)]
    # A name of a value that is also called is a function of the language somewhere else in the file.
    called = set(CALLED.findall(text)) - set(CALLABLE.findall(text))
    own = [it for it in dict.fromkeys(declared) if it not in known | called and not PARTS.fullmatch(it)]
    taken, short = set(tokens) | known, {}
    free = (name for number in range(len(taken) + len(own) + 1) if (name := f"n{number}") not in taken)
    short.update(zip(own, free))
    return "".join(short.get(it, it) for it in tokens).strip() + "\n"


def names_of_others(folder):
    """The names of the engine that a material meets, and the words of the scenes, which name its numbers and
    images."""
    drawing = ENGINE / "crates/forja-render/src"
    shaders = ("".join(tokens_of(file.read_text(encoding="utf-8"))) for file in drawing.glob("*.wgsl"))
    # What the engine writes around a material.
    others = [drawing / "coats.rs", drawing / "device.rs", *Path(folder).rglob("*.json")]
    texts = [*shaders, *(file.read_text(encoding="utf-8") for file in others)]
    return {name for text in texts for name in NAME.findall(text)}


def quiet_files(folder):
    materials = [file for file in Path(folder).rglob("*.wgsl") if file.is_file()]
    known = names_of_others(folder) if materials else set()
    for file in materials:
        file.write_text(quiet_material(file.read_text(encoding="utf-8"), known), encoding="utf-8")


def warn_of_folders(program, game, engine=ENGINE):
    """Says it when a path of this computer is still in the program, as with RUSTFLAGS in the environment."""
    content = Path(program).read_bytes()
    for folder in hidden_folders(game, engine):
        if (folder + os.sep).encode() in content:
            print(f"warning: the program tells the path {folder}; unset RUSTFLAGS", file=sys.stderr)


def main():
    if len(sys.argv) != 3 or sys.argv[1] not in ("options", "files"):
        sys.exit(__doc__)
    if sys.argv[1] == "options":
        print(json.dumps(cargo_options(sys.argv[2])))
    else:
        quiet_files(sys.argv[2])


if __name__ == "__main__":
    main()
