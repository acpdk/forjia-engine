"""Compares how much work pictures are now with how much they were in another commit.

    python3 scripts/compare_work.py [--base origin/main] [--scenes day,pixels]

It counts the instructions that the processor runs, with Valgrind and a software graphics driver, instead of
taking the time. The same program gives the same number, however busy the computer is, so a small change is
seen with one play. It needs Linux, `valgrind` and what `sh scripts/ci.sh fast` needs.

It prints one JSON object. For each scene of `scripts/pictures/`, in millions of instructions, and how much
more there are now, in percent:

- `prepare`: from the start of the program to the first picture, which grows with the length of the shaders.
- `first`: until the first picture is there, when the driver compiles the shaders.
- `picture`: the `others`, each with its ticks and compared with itself. This is the middle growth.
- `worst`: the largest growth of those. If it grows alone, it is a new stutter.

The exit code is 1 if one of them grows more than its limit in `LIMITS`, unless a commit since the base has a
line `Costs-more: REASON`. Work is not time: a graphics card does other things fast. `compare_speed.py`
compares times, and `measure` takes those of a graphics card.
"""

import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import check_pictures

ROOT = Path(__file__).resolve().parent.parent
# In percent.
LIMITS = {"prepare": 2, "first": 2, "picture": 0.5, "worst": 2}
# Each picture is two ticks. What ends the program goes with the last one. The scenes of `HEAVY` take ten times longer.
TICKS = 24
HEAVY = {"day": 4, "night": 4}
DRAW = "*Renderer*::draw"
DRIVER = "/usr/share/vulkan/icd.d/lvp_icd.json"
# The driver draws in the thread that asks for it, always for a processor of the same width, and keeps nothing for the
# next time. With `nopt` it compiles in half the time, which is most of what this counts.
ENVIRONMENT = {"LP_NUM_THREADS": "0", "LP_NATIVE_VECTOR_WIDTH": "256", "MESA_SHADER_CACHE_DISABLE": "true",
               "GALLIVM_PERF": "nopt", "VK_DRIVER_FILES": DRIVER}


def build(folder, target, program):
    """Leaves in `program` the project `starter` of the commit in `folder`, with the names of its functions."""
    subprocess.run(["cargo", "build", "--profile", "optimized", "--locked", "--target-dir", target, "-p", "starter"],
                   cwd=folder, check=True, env={**os.environ, "CARGO_PROFILE_OPTIMIZED_STRIP": "none"})
    shutil.copy2(target / "optimized/starter", program)
    return program


def work_of(parts, pictures):
    """From the instructions between one picture and the next, in order. Those drawn before the `pictures` that
    `measure` takes the time of, to load the level, are of the first one."""
    prepare, *drawn = parts
    last = len(drawn) - pictures + 1
    return {"prepare": prepare, "first": sum(drawn[:last]), "others": drawn[last:]}


def count(program, scene, scenes):
    """The work of a scene of the folder `scenes`."""
    with tempfile.TemporaryDirectory() as folder:
        out, inputs = Path(folder) / "count", Path(folder) / "inputs.json"
        inputs.write_text(json.dumps({"format": 1, "ticks": HEAVY.get(scene, TICKS), "spans": []}))
        done = subprocess.run(["valgrind", "--tool=callgrind", f"--callgrind-out-file={out}",
                               f"--dump-before={DRAW}", program, "measure", f"{scene}.json", "--inputs", inputs,
                               "--width", str(check_pictures.WIDTH), "--height", str(check_pictures.HEIGHT)],
                              cwd=scenes, env={**os.environ, **ENVIRONMENT}, capture_output=True, check=False)
        if done.returncode != 0:
            sys.exit(f"{scene}: {done.stdout.decode()}{done.stderr.decode()[-2000:]}")
        pictures = json.loads(done.stdout)["data"]["pictures"]
        # Those before each picture have a number, and what is left has none.
        before = sorted(Path(folder).glob(f"{out.name}.*"), key=lambda it: int(it.suffix[1:]))
        parts = [int(re.search(r"^summary: (\d+)", it.read_text(), re.M)[1]) for it in [*before, out]]
        return work_of(parts, pictures)


def compare(before, now):
    """`before` and `now` are the work of one scene."""
    def more(old, new):
        return round(new / old * 100 - 100, 2)

    def millions(work):
        return {name: [round(it / 1e6) for it in some] if name == "others" else round(some / 1e6)
                for name, some in work.items()}

    others = [more(old, new) for old, new in zip(before["others"], now["others"], strict=True)]
    found = {"prepare": more(before["prepare"], now["prepare"]), "first": more(before["first"], now["first"]),
             "picture": statistics.median(others), "worst": max(others)}
    return {"before": millions(before), "now": millions(now), "more_percent": found,
            "grew": [name for name, limit in LIMITS.items() if found[name] > limit]}


def reasons_in(messages):
    """What the messages of the commits say about a cost that is known."""
    return re.findall(r"^Costs-more: *(\S.*)$", messages, re.M)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--base", default="origin/main")
    parser.add_argument("--scenes", default=",".join(check_pictures.SCENES))
    options = parser.parse_args()
    scenes = options.scenes.split(",")

    def git(*words):
        return subprocess.run(["git", *words], cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout.strip()

    base = git("merge-base", options.base, "HEAD")
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        git("worktree", "add", "--detach", str(folder / "base"), base)
        try:
            # Never the same target for both: Cargo would take what it built of one commit for the other.
            programs = (build(folder / "base", ROOT / "target/work-base", folder / "before"),
                        build(ROOT, ROOT / "target/work", folder / "now"))
        finally:
            git("worktree", "remove", "--force", str(folder / "base"))
        # Both play the scenes of now, so that only the engine differs.
        check_pictures.write_scenes(folder)
        with ThreadPoolExecutor(os.cpu_count()) as pool:
            counts = {scene: [pool.submit(count, program, scene, folder) for program in programs] for scene in scenes}
            found = {scene: compare(*(it.result() for it in both)) for scene, both in counts.items()}
    grew = [scene for scene, it in found.items() if it["grew"]]
    reasons = reasons_in(git("log", "--format=%B", f"{base}..HEAD"))
    print(json.dumps({"ok": not grew or bool(reasons), "grew": grew, "known_because": reasons, "base": base,
                      "scenes": found}, indent=2))
    sys.exit(1 if grew and not reasons else 0)


if __name__ == "__main__":
    main()
