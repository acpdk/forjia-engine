"""Draws the scenes of `check_pictures.py` on a simulated iPhone.

    python3 scripts/draw_ios.py Starter.app FOLDER

It runs on a Mac with Xcode, and Starter.app is the package of `starter` for the simulator.
"""

import json
import os
import plistlib
import shutil
import subprocess
import sys
import time
from pathlib import Path

import check_pictures
from play_ios import home_of, simctl, simulated_iphone

SECONDS = 300
REPORTS = Path.home() / "Library/Logs/DiagnosticReports"


def is_running(process):
    try:
        os.kill(process, 0)
    except ProcessLookupError:
        return False
    return True


def why(process, name):
    """What the Mac knows of a game that gave no answer."""
    if is_running(process):
        sample = subprocess.run(["sample", str(process), "2"], capture_output=True, text=True)
        return f"it is still running\n{sample.stdout[:20000]}"
    # The Mac takes a moment to write why a program failed.
    time.sleep(10)
    reports = sorted(REPORTS.glob(f"{name}*"), key=lambda it: it.stat().st_mtime)
    return f"it ended\n{reports[-1].read_text()[:20000] if reports else 'without a report'}"


def draw(phone, about, scene, folder):
    """Starts the game once for `scene`, and waits for its answer."""
    answer, errors = folder / f"{scene}.answer.json", folder / f"{scene}.errors.txt"
    command = check_pictures.capture(scene, folder / f"{scene}.png", folder)
    started = simctl("launch", "--terminate-running-process", f"--stdout={answer}", f"--stderr={errors}",
                     phone, about["CFBundleIdentifier"], *command, text=True)
    process = int(started.split()[-1])
    end = time.monotonic() + SECONDS
    while is_running(process) and time.monotonic() < end:
        time.sleep(0.5)
    text = answer.read_text() if answer.exists() else ""
    if not (text and json.loads(text)["ok"]):
        said = errors.read_text() if errors.exists() else "it wrote no errors"
        sys.exit(f"{scene} was not drawn\n{text}\n{said}\n{'' if text else why(process, about['CFBundleExecutable'])}")
    print(f"{scene}: drawn by {json.loads(text)['data']['adapter']}", flush=True)


def main():
    package, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    about = plistlib.loads((package / "Info.plist").read_bytes())
    phone = simulated_iphone()
    simctl("bootstatus", phone, "-b")
    simctl("install", phone, package)
    folder = home_of(phone) / "pictures"
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    check_pictures.write_scenes(folder)
    for scene in check_pictures.SCENES:
        draw(phone, about, scene, folder)
        shutil.copy(folder / f"{scene}.png", out)


if __name__ == "__main__":
    main()
