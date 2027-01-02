#!/usr/bin/env python3
"""Checks that whole scenes, from pixel art to realistic, look the same on every system.

    python3 scripts/check_pictures.py draw FOLDER       draws them here, with `capture`
    python3 scripts/check_pictures.py compare FOLDER    compares what each system drew

`compare` expects a folder in FOLDER for each system, with what `draw` left there. All are compared with
`linux`. The scenes are those of `scripts/pictures/`, drawn by the project without a game.

Two pictures are the same when a person sees no difference. Graphics cards round differently, so some
pixels of an edge or of a fine texture may change, but no part of the picture: that is what the average
of each square of pixels tells.
"""

import argparse
import json
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts/pictures"))
import assets  # noqa: E402

SCENES = sorted(it.stem for it in (ROOT / "scripts/pictures").glob("*.json"))
REFERENCE = "linux"
WIDTH, HEIGHT = 480, 270
TICK = 60
INPUTS = "idle.txt"
# A colour goes from 0 to 255. Differences up to this one are not seen, and only a few pixels may have
# more.
TOLERANCE = 8
MOST_DIFFERENT = 0.01
# Pixels of the side of a square, and how far its average colour may be from that of the other picture.
SQUARE = 16
SQUARE_TOLERANCE = 10


def write_scenes(folder):
    """The scenes with their files and the inputs of a player who does nothing."""
    for scene in SCENES:
        (folder / f"{scene}.json").write_bytes((ROOT / f"scripts/pictures/{scene}.json").read_bytes())
    (folder / INPUTS).write_text(json.dumps({"format": 1, "ticks": TICK, "spans": []}))
    assets.write(folder)


def capture(scene, out, folder=Path()):
    """The command line that draws a scene of `folder`."""
    return ["capture", str(folder / f"{scene}.json"), "--inputs", str(folder / INPUTS), "--tick", str(TICK),
            "--width", str(WIDTH), "--height", str(HEIGHT), "--out", str(out)]


def draw(out):
    out = out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    program = ["cargo", "run", "-q", "--locked", "--manifest-path", str(ROOT / "Cargo.toml"), "-p", "starter", "--"]
    with tempfile.TemporaryDirectory() as folder:
        write_scenes(Path(folder))
        for scene in SCENES:
            done = subprocess.run([*program, *capture(scene, out / f"{scene}.png")], cwd=folder,
                                  stdout=subprocess.PIPE, text=True)
            if done.returncode != 0:
                sys.exit(f"{scene} was not drawn\n{done.stdout}")
            print(f"{scene}: drawn by {json.loads(done.stdout)['data']['adapter']}", flush=True)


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


def difference(ours, theirs):
    """The share of pixels that differ, and the most that the average colour of a square does."""
    if (len(ours), len(ours[0])) != (len(theirs), len(theirs[0])):
        return 1.0, 255.0
    squares, different = {}, 0
    for y, rows in enumerate(zip(ours, theirs)):
        for x, (one, other) in enumerate(zip(*rows)):
            if one == other:
                continue
            change = [a - b for a, b in zip(one, other)]
            different += max(map(abs, change)) > TOLERANCE
            sums = squares.setdefault((x // SQUARE, y // SQUARE), [0, 0, 0])
            for index in range(3):
                sums[index] += change[index]
    # A square cut by the side of the picture has fewer pixels, and counts for less.
    most = max((abs(it) for sums in squares.values() for it in sums), default=0) / SQUARE**2
    return different / (len(ours) * len(ours[0])), most


def is_same(name, ours, theirs):
    """Says how much two pictures differ, and whether a person would not see it."""
    share, square = difference(pixels(ours), pixels(theirs))
    good = share <= MOST_DIFFERENT and square <= SQUARE_TOLERANCE
    print(f"{name}: {'the same' if good else 'ANOTHER PICTURE'}, {share:.2%} of the pixels differ and "
          f"a square by {square:.1f}", flush=True)
    return good


def compare(folder):
    systems = sorted(it.name for it in folder.iterdir() if it.is_dir() and it.name != REFERENCE)
    if not systems:
        sys.exit(f"{folder} has no pictures to compare with those of {REFERENCE}")
    results = [is_same(f"{system} {scene}", folder / REFERENCE / f"{scene}.png", folder / system / f"{scene}.png")
               for system in systems for scene in SCENES]
    if not all(results):
        sys.exit("some scenes do not look the same on every system")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("command", choices=["draw", "compare"])
    parser.add_argument("folder", type=Path)
    options = parser.parse_args()
    {"draw": draw, "compare": compare}[options.command](options.folder)


if __name__ == "__main__":
    main()
