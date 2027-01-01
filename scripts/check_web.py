"""Checks that the examples do in a browser the same as on this computer.

    python3 scripts/check_web.py [FOLDER]

- The same scene and inputs give the same answer, with the hash of the world, also with physics.
- A saved game goes on in the same way.
- The scenes of `check_pictures.py` look the same. Their pictures stay in FOLDER.
- Keys and fingers move the game, and the sound goes out.
- A page plays in the same game as a program, served by another.
- A mistake gives the exit code of the program.

It needs what `package_web.py` and `play_web.py` need, and a graphics driver for `capture`.
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

import check_pictures

ROOT = Path(__file__).resolve().parent.parent
RUNS = [("minimal", "arena", "win"), ("lift", "flat", "flat_win"), ("lift", "full", "full_win")]
GAMES = ["minimal", "lift", "starter"]
PLAY = ["play", "scenes/arena.json", "--bindings", "bindings.json"]
WIDTH, HEIGHT = 480, 270


def script(name, *arguments):
    command = [sys.executable, ROOT / "scripts" / name, *arguments]
    return subprocess.run(command, stdout=subprocess.PIPE, text=True)


def in_browser(package, *arguments, code=0):
    done = script("play_web.py", package, *arguments)
    if done.returncode != code:
        sys.exit(f"{arguments}: exit code {done.returncode} instead of {code}\n{done.stdout}")
    return json.loads(done.stdout)


def on_this_computer(game, *arguments):
    command = ["cargo", "run", "-q", "--locked", "--manifest-path", ROOT / "Cargo.toml", "-p", game, "--"]
    done = subprocess.run([*command, *arguments], cwd=ROOT / "games" / game, check=True,
                          stdout=subprocess.PIPE)
    return json.loads(done.stdout)


def compare_pictures(package, folder):
    """Leaves the pictures of the two in `folder`, as `check_pictures.py compare` expects them."""
    check_pictures.draw(folder / "linux")
    files = package / "files"
    check_pictures.write_scenes(files)
    (package / "files.json").write_text(json.dumps(sorted(it.name for it in files.iterdir() if it.is_file())))
    (folder / "browser").mkdir(exist_ok=True)
    for scene in check_pictures.SCENES:
        out = folder / "browser" / f"{scene}.png"
        command = check_pictures.capture(scene, out.name)
        in_browser(package, "--size", f"{WIDTH}x{HEIGHT}", "--picture", out, "--", *command)
    check_pictures.compare(folder)


def check_saved(package):
    """A game saved on this computer goes on in the browser as it does here."""
    saved = package / "files/saved.json"
    names = package / "files.json"
    names.write_text(json.dumps([*json.loads(names.read_text()), saved.name]))
    inputs = ("--inputs", "inputs/win.json")
    on_this_computer("minimal", "save", "scenes/arena.json", *inputs, "--tick", "100", "--out", saved)
    here, there = (["run", "scenes/arena.json", *inputs, "--from", path] for path in (saved, saved.name))
    if in_browser(package, "--", *there) != on_this_computer("minimal", *here):
        sys.exit("a saved game goes on in another way in the browser")
    print("a saved game goes on in the same way")


def check_player(package):
    """The first coin is two seconds to the right."""
    ticks, size = ["--ticks", "360"], ("--size", f"{WIDTH}x{HEIGHT}")
    # The stick is 0.3 of the height from the lower left corner.
    x, y = 0.3 * HEIGHT / WIDTH, 0.7
    for push in (("--hold", "KeyD:0:2.5"), ("--finger", f"{x},{y},{x + 0.2},{y}:0:2.5")):
        data = in_browser(package, *size, *push, "--", *PLAY, "--sounds", "sounds.json", *ticks)["data"]
        if not data["state"]["coins"]:
            sys.exit(f"{push} did not reach the first coin")
        if not data["pictures"]["presses"]["count"]:
            sys.exit(f"nobody measured the press of {push}")
        # It is there since the program of the speakers has mixed.
        if not (data["sound"] and data["sound"]["delay_ms"]):
            sys.exit("the speakers never asked for sound")
    print("a key and a finger reach the first coin, with sound")


def check_together(package):
    """The server and a player are programs of this computer, and the other player is the page."""
    program, folder = ROOT / "target/debug/together", ROOT / "examples/together"
    subprocess.run(["cargo", "build", "-q", "--locked", "-p", "together"], cwd=ROOT, check=True)
    serve = [program, "serve", "scene.json", "--address", "127.0.0.1:0", "--players", "2", "--ticks", "720"]
    with subprocess.Popen(serve, cwd=folder, stdout=subprocess.PIPE, text=True) as server:
        try:
            place = json.loads(server.stdout.readline())
            trust = ("--fingerprint", place["fingerprint"])
            join = [program, "join", place["address"], "scene.json", *trust, "--inputs", "inputs.json"]
            with subprocess.Popen(join, cwd=folder, stdout=subprocess.PIPE, text=True) as other:
                try:
                    seen = in_browser(package, "--size", f"{WIDTH}x{HEIGHT}", "--hold", "KeyD:0:2", "--",
                                      "play", "scene.json", "--bindings", "bindings.json", "--join",
                                      place["address"], *trust)["data"]
                    joined = json.loads(other.stdout.read())
                finally:
                    other.kill()
            served = json.loads(server.stdout.read())["data"]
        finally:
            server.kill()
    if not joined["ok"] or seen["hash"] != served["hash"]:
        sys.exit(f"the page did not play the game of the server: {seen}, {served}, {joined}")
    print("a page and a program play the same game")


def main():
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        packages = {game: folder / game for game in [*GAMES, "together"]}
        for game, package in packages.items():
            place = ROOT / ("games" if game in GAMES else "examples") / game
            built = script("package_web.py", place, "--out", package, "--debug", "--", *PLAY)
            if built.returncode != 0:
                sys.exit(f"{game} was not packaged")
        for game, scene, inputs in RUNS:
            command = ["run", f"scenes/{scene}.json", "--inputs", f"inputs/{inputs}.json", "--expect", "won"]
            if in_browser(packages[game], "--", *command) != on_this_computer(game, *command):
                sys.exit(f"{game} {scene} gives another answer in the browser")
            print(f"{game} {scene}: the same answer")
        in_browser(packages["minimal"], "--", "check", "scenes/nothing.json", code=2)
        check_saved(packages["minimal"])
        pictures = Path(sys.argv[1]) if len(sys.argv) > 1 else folder / "pictures"
        compare_pictures(packages["starter"], pictures)
        check_player(packages["minimal"])
        check_together(packages["together"])


if __name__ == "__main__":
    main()
