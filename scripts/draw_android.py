"""Draws the scenes of `check_pictures.py` on the Android x86-64 that `adb` reaches.

    python3 scripts/draw_android.py FOLDER

A program without a window runs from the console of the device, so this needs what `package_android.py`
needs but the JDK.
"""

import subprocess
import sys
import tempfile
from pathlib import Path

import check_pictures
import package_android

THERE = "/data/local/tmp/pictures"
SECONDS = 300


def adb(*command):
    done = subprocess.run(["adb", *command], capture_output=True, text=True, timeout=SECONDS)
    if done.returncode != 0:
        # A program that the system stops says nothing itself.
        log = subprocess.run(["adb", "logcat", "-d", "-t", "200"], capture_output=True, text=True, timeout=SECONDS)
        sys.exit(f"adb {command[0]}: exit code {done.returncode}\n{done.stdout}{done.stderr}\n{log.stdout}")
    return done.stdout


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    program = package_android.build("starter", "x86_64-linux-android", is_library=False)
    with tempfile.TemporaryDirectory() as folder:
        check_pictures.write_scenes(Path(folder))
        adb("shell", f"rm -rf {THERE}")
        adb("push", folder, THERE)
    adb("push", str(program), f"{THERE}/program")
    for scene in check_pictures.SCENES:
        command = " ".join(check_pictures.capture(scene, f"{scene}.png"))
        print(adb("shell", f"cd {THERE} && chmod +x program && ./program {command}").strip())
        adb("pull", f"{THERE}/{scene}.png", str(out))


if __name__ == "__main__":
    main()
