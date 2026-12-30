"""Compares how long pictures take now with how long they took in another commit, on this computer.

    python3 scripts/compare_speed.py [--base origin/main] [--rounds 6] [--limit 3] [--size 1280x720]

It builds both and plays the same logs with `measure` in both at the same time, each on half of the
processors, which they swap in every round. So whatever else the computer does slows both down alike.
It prints one JSON object: for each scene, the middle time of a picture, the longest and that of a tick,
in milliseconds, and how much more a picture takes now, in percent. The exit code is 1 if a picture
takes `--limit` percent more in any scene, or the longest one 30 percent more, which is a new stutter.

With a software driver, two builds of the same code were less than 2 percent apart in 3 scenes, and a change
that costs 1.2 ms in each picture was seen in all of them. Those times say whether a change costs more, not
how fast a graphics card is.
"""

import argparse
import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCENES = [
    ("minimal", "scenes/arena.json", [{"from": 0, "to": 120, "actions": ["right"]}]),
    ("lift", "scenes/full.json", []),
    ("starter", "scenes/main.json", []),
]
# Two seconds of each game: 120 pictures.
TICKS = 240
# The longest picture changes much more from one time to the next.
LONGEST_LIMIT = 30


def build(folder, programs):
    """Leaves in `programs` those of the commit in `folder`."""
    games = [part for game, _, _ in SCENES for part in ("-p", game)]
    # Never the same folder for both: Cargo would take what it built of one commit for the other. The
    # first time takes minutes, because the libraries are compiled again.
    target = ROOT / "target" / ("speed-base" if folder != ROOT else "")
    subprocess.run(["cargo", "build", "--profile", "optimized", "--locked", "--target-dir", target,
                    *games], cwd=folder, check=True)
    programs.mkdir()
    for game, _, _ in SCENES:
        shutil.copy2(target / "optimized" / game, programs)
    return programs


def start(program, folder, scene, inputs, size, processors):
    width, height = size.split("x")
    return subprocess.Popen([program, "measure", scene[1], "--inputs", inputs, "--width", width,
                             "--height", height], cwd=folder / "games" / scene[0], stdout=subprocess.PIPE,
                            preexec_fn=lambda: os.sched_setaffinity(0, processors))


def folder_for(base, scene):
    """Where the base finds a scene: that of now, so that only the engine differs, or its own if the format of
    scenes changed since then."""
    formats = [json.loads((folder / "games" / scene[0] / scene[1]).read_text())["format"]
               for folder in (base, ROOT)]
    return ROOT if formats[0] == formats[1] else base


def times_of(process):
    answer = json.loads(process.communicate()[0])
    if not answer["ok"] or "draw_ms" not in answer["data"]:
        sys.exit(f"one of the commits cannot measure a play: {answer['summary']}")
    data = answer["data"]
    return {"picture": data["draw_ms"]["middle"], "longest": data["draw_ms"]["longest"],
            "tick": data["rules_ms"]["middle"]}


def compare(before, now, limit):
    """`before` and `now` have the times of each round of one scene."""
    def middle(rounds):
        return {name: round(statistics.median(one[name] for one in rounds), 2) for name in rounds[0]}

    def more(name):
        # Those of one round had the same luck.
        ratios = [new[name] / old[name] for old, new in zip(before, now, strict=True)]
        return round(statistics.median(ratios) * 100 - 100, 1)

    return {"before_ms": middle(before), "now_ms": middle(now), "more_percent": more("picture"),
            "longest_more_percent": more("longest"),
            "is_slower": more("picture") > limit or more("longest") > LONGEST_LIMIT}


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base", default="origin/main")
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--limit", type=float, default=3)
    parser.add_argument("--size", default="1280x720")
    options = parser.parse_args()
    processors = sorted(os.sched_getaffinity(0))
    if len(processors) < 2:
        sys.exit("it needs two processors, one for each commit")
    middle = len(processors) // 2
    halves = processors[:middle], processors[middle : 2 * middle]
    with tempfile.TemporaryDirectory() as folder:
        base = Path(folder) / "base"
        subprocess.run(["git", "worktree", "add", "--detach", base, options.base], cwd=ROOT,
                       check=True, stdout=sys.stderr)
        try:
            programs = build(base, Path(folder) / "old"), build(ROOT, Path(folder) / "new")
            found = {}
            for scene in SCENES:
                inputs = Path(folder) / f"{scene[0]}.json"
                inputs.write_text(json.dumps({"format": 1, "ticks": TICKS, "spans": scene[2]}))
                folders = folder_for(base, scene), ROOT
                times = ([], [])
                for turn in range(options.rounds):
                    playing = [start(programs[side] / scene[0], folders[side], scene, inputs, options.size,
                                     halves[(side + turn) % 2]) for side in (0, 1)]
                    for side, process in enumerate(playing):
                        times[side].append(times_of(process))
                found[f"{scene[0]} {Path(scene[1]).stem}"] = compare(*times, options.limit)
        finally:
            subprocess.run(["git", "worktree", "remove", "--force", base], cwd=ROOT, check=True)
    slower = [name for name, scene in found.items() if scene["is_slower"]]
    print(json.dumps({"ok": not slower, "slower": slower, "base": options.base,
                      "size": options.size, "scenes": found}, indent=2))
    sys.exit(1 if slower else 0)


if __name__ == "__main__":
    main()
