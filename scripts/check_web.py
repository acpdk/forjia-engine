"""Checks that the examples do in a browser the same as on this computer.

    python3 scripts/check_web.py

- The same scene and inputs give the same answer, with the hash of the world, also with physics.
- A saved game goes on in the same way.
- The picture of a tick is the same but for a few pixels at the edges, which each driver rounds.
- Keys and fingers move the game, and the sound goes out.
- A mistake gives the exit code of the program.

It needs what `package_web.py` and `play_web.py` need, and a graphics driver for `capture`.
"""

import json
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUNS = [("minimal", "arena", "win"), ("lift", "flat", "flat_win"), ("lift", "full", "full_win")]
PLAY = ["play", "scenes/arena.json", "--bindings", "bindings.json"]
WIDTH, HEIGHT = SIZE = 480, 270
TICK = 60
# Differences of a colour up to this one are not seen. More pixels than these are another picture.
TOLERANCE = 8
MOST_DIFFERENT = WIDTH * HEIGHT // 500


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


def pixels(path):
    """The rows of a PNG of 8 bits without alternate lines, with 3 numbers for each pixel."""
    data, at, packed, head = path.read_bytes(), 8, b"", None
    while at < len(data):
        length, kind = int.from_bytes(data[at : at + 4]), data[at + 4 : at + 8]
        body = data[at + 8 : at + 8 + length]
        head = body if kind == b"IHDR" else head
        packed += body if kind == b"IDAT" else b""
        at += length + 12
    width, channels = int.from_bytes(head[:4]), {2: 3, 6: 4}[head[9]]
    raw, step = zlib.decompress(packed), width * channels
    before, rows = bytearray(step), []
    for start in range(0, len(raw), step + 1):
        rule, row = raw[start], bytearray(raw[start + 1 : start + 1 + step])
        for index in range(step):
            left = row[index - channels] if index >= channels else 0
            corner = before[index - channels] if index >= channels else 0
            up = before[index]
            nearest = min((left, up, corner), key=lambda it: abs(left + up - corner - it))
            row[index] = (row[index] + (0, left, up, (left + up) // 2, nearest)[rule]) % 256
        before = row
        rows.append([row[index : index + 3] for index in range(0, step, channels)])
    return rows


def check_picture(package, folder):
    idle = folder / "idle.json"
    idle.write_text(json.dumps({"format": 1, "ticks": TICK, "spans": []}))
    ours, theirs = folder / "computer.png", folder / "browser.png"
    on_this_computer("minimal", "capture", "scenes/arena.json", "--inputs", idle, "--tick", str(TICK),
                     "--width", str(WIDTH), "--height", str(HEIGHT), "--out", ours)
    size = f"{WIDTH}x{HEIGHT}"
    in_browser(package, "--size", size, "--picture", theirs, "--", *PLAY, "--ticks", str(TICK))
    pairs = [pair for rows in zip(pixels(ours), pixels(theirs), strict=True)
             for pair in zip(*rows, strict=True)]
    different = sum(any(abs(a - b) > TOLERANCE for a, b in zip(*pair)) for pair in pairs)
    if different > MOST_DIFFERENT:
        sys.exit(f"{different} pixels of the browser are not those of the computer")
    print(f"the picture is the same but for {different} pixels")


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
        if not (data["sound"] and data["sound"]["slowest_mix_ms"] > 0):
            sys.exit("the speakers never asked for sound")
    print("a key and a finger reach the first coin, with sound")


def main():
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        packages = {game: folder / game for game, *_ in RUNS}
        for game, package in packages.items():
            built = script("package_web.py", ROOT / "games" / game, "--out", package, "--debug", "--", *PLAY)
            if built.returncode != 0:
                sys.exit(f"{game} was not packaged")
        for game, scene, inputs in RUNS:
            command = ["run", f"scenes/{scene}.json", "--inputs", f"inputs/{inputs}.json", "--expect", "won"]
            if in_browser(packages[game], "--", *command) != on_this_computer(game, *command):
                sys.exit(f"{game} {scene} gives another answer in the browser")
            print(f"{game} {scene}: the same answer")
        in_browser(packages["minimal"], "--", "check", "scenes/nothing.json", code=2)
        check_saved(packages["minimal"])
        check_picture(packages["minimal"], folder)
        check_player(packages["minimal"])


if __name__ == "__main__":
    main()
