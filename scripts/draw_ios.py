"""Draws the scenes of `check_pictures.py` on a simulated iPhone.

    python3 scripts/draw_ios.py Starter.app FOLDER

It runs on a Mac with Xcode, and Starter.app is the package of `starter` for the simulator. The programs of
a simulated iPhone read and write the files of the Mac.
"""

import json
import plistlib
import sys
import tempfile
import time
from pathlib import Path

import check_pictures
from play_ios import simctl, simulated_iphone

SECONDS = 600


def draw(phone, game, scene, folder, out):
    """Starts the game once for `scene`, and waits for its answer."""
    answer, errors = folder / f"{scene}.answer.json", folder / f"{scene}.errors.txt"
    command = check_pictures.capture(scene, out / f"{scene}.png", folder)
    simctl("launch", "--terminate-running-process", f"--stdout={answer}", f"--stderr={errors}", phone, game,
           *command)
    end = time.monotonic() + SECONDS
    while time.monotonic() < end:
        # The answer is one line, which is written last.
        text = answer.read_text() if answer.exists() else ""
        if text.endswith("\n"):
            break
        time.sleep(0.5)
    if not (text and json.loads(text)["ok"]):
        sys.exit(f"{scene} was not drawn\n{text}\n{errors.read_text() if errors.exists() else ''}")
    print(f"{scene}: drawn by {json.loads(text)['data']['adapter']}", flush=True)


def main():
    package, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    game = plistlib.loads((package / "Info.plist").read_bytes())["CFBundleIdentifier"]
    phone = simulated_iphone()
    simctl("bootstatus", phone, "-b")
    simctl("install", phone, package)
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder).resolve()
        check_pictures.write_scenes(folder)
        for scene in check_pictures.SCENES:
            draw(phone, game, scene, folder, out)


if __name__ == "__main__":
    main()
