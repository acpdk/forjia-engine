"""Plays the minimal game on the Android that `adb` reaches, with a finger on the stick.

    python3 scripts/play_android.py minimal.apk
"""

import json
import re
import subprocess
import sys
import time

GAME = "engine.forja.minimal"
SECONDS_TO_FINISH = 90
WORTH_READING = r" (SDL|System.err|AndroidRuntime|DEBUG|libc|vulkan)\b|forja|RustStd"
SECONDS_TO_START = 300
BOOT = "while [ \"$(getprop sys.boot_completed)\" != 1 ]; do sleep 1; done"


def adb(*command, limit=120):
    command = ["adb", *command]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, timeout=limit).stdout


def touch(action, x, y):
    adb("shell", "input", "touchscreen", "motionevent", action, str(round(x)), str(round(y)))


def answer():
    """What the game printed, or nothing while it plays."""
    text = adb("shell", f"run-as {GAME} cat files/answer.json 2>/dev/null || true")
    return json.loads(text) if text.strip() else None


def main():
    adb("wait-for-device", "shell", BOOT, limit=SECONDS_TO_START)
    adb("install", "-r", sys.argv[1])
    adb("logcat", "-c")
    adb("shell", "am", "start", "-W", "-n", f"{GAME}/engine.forja.GameActivity")
    time.sleep(3)
    width, height = map(int, re.findall(r"(\d+)x(\d+)", adb("shell", "wm", "size"))[-1])
    shorter = min(width, height)
    # The stick is 0.3 from the lower left corner. The first coin is two seconds to the right.
    x, y = 0.3 * shorter, height - 0.3 * shorter
    touch("DOWN", x, y)
    touch("MOVE", x + 0.5 * shorter, y)
    time.sleep(4)
    touch("UP", x, y)
    found = None
    for _ in range(SECONDS_TO_FINISH):
        found = answer()
        if found:
            break
        time.sleep(1)
    print(json.dumps(found, indent=2))
    if not (found and found["ok"] and found["data"]["frames_shown"] > 0):
        log = adb("logcat", "-d").splitlines()
        print("\n".join(line for line in log if re.search(WORTH_READING, line)))
        sys.exit("the game did not play")
    if not found["data"]["events_total"]:
        sys.exit("the finger did not reach the first coin")


if __name__ == "__main__":
    main()
