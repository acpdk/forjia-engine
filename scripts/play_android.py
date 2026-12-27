"""Plays the minimal game on the Android that `adb` reaches, with a finger on the stick, and leaves
it once for another application.

    python3 scripts/play_android.py minimal.apk
"""

import json
import re
import subprocess
import sys
import time

GAME = "engine.forja.minimal"
SECONDS_TO_FINISH = 90
SECONDS_TO_CLOSE = 30
# Android moves the window into its place for a moment, which also changes the screen.
SECONDS_TO_SHOW = 3
WORTH_READING = r" (SDL|System.err|AndroidRuntime|DEBUG|libc|vulkan)\b|forja|RustStd"
SECONDS_TO_START = 300
BOOT = "while [ \"$(getprop sys.boot_completed)\" != 1 ]; do sleep 1; done"


def adb(*command, limit=120):
    command = ["adb", *command]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, timeout=limit).stdout


def touch(action, x, y):
    adb("shell", "input", "touchscreen", "motionevent", action, str(round(x)), str(round(y)))


def middle_of_screen():
    """The pixels of the middle rows, away from the clock and the buttons of the system."""
    command = ["adb", "exec-out", "screencap"]
    pixels = subprocess.run(command, check=True, stdout=subprocess.PIPE, timeout=120).stdout
    return pixels[len(pixels) // 4 : len(pixels) // 4 * 3]


def push_and_look(x, y, side):
    """Pushes the stick for two seconds. Whether the screen changed while the game ran."""
    before = middle_of_screen()
    touch("DOWN", x, y)
    touch("MOVE", x + side, y)
    time.sleep(2)
    after = middle_of_screen()
    touch("UP", x, y)
    return after != before and is_running()


def answer():
    """What the game printed, or nothing while it plays."""
    text = adb("shell", f"run-as {GAME} cat files/answer.json 2>/dev/null || true")
    return json.loads(text) if text.strip() else None


def start():
    adb("shell", "am", "start", "-W", "-n", f"{GAME}/engine.forja.GameActivity")


def is_running():
    return bool(adb("shell", f"pidof {GAME} || true").strip())


def main():
    adb("wait-for-device", "shell", BOOT, limit=SECONDS_TO_START)
    adb("install", "-r", sys.argv[1])
    adb("logcat", "-c")
    start()
    width, height = map(int, re.findall(r"(\d+)x(\d+)", adb("shell", "wm", "size"))[-1])
    shorter = min(width, height)
    # The stick is 0.3 from the lower left corner. The first coin is two seconds to the right.
    x, y = 0.3 * shorter, height - 0.3 * shorter
    end = time.monotonic() + SECONDS_TO_FINISH
    drawn_before = drawn_after = 0
    # The game misses a finger that lands before its window is ready, so it lands again and again.
    while not (found := answer()) and time.monotonic() < end:
        is_drawn = push_and_look(x, y, 0.5 * shorter)
        if drawn_before:
            drawn_after += is_drawn
        elif is_drawn:
            drawn_before = 1
            adb("shell", "input", "keyevent", "HOME")
            time.sleep(3)
            start()
            time.sleep(SECONDS_TO_SHOW)
    print(json.dumps(found, indent=2))
    if not (found and found["ok"] and found["data"]["frames_shown"] > 0):
        print(adb("shell", f"run-as {GAME} cat files/errors.txt || true"))
        log = adb("logcat", "-d").splitlines()
        print("\n".join(line for line in log if re.search(WORTH_READING, line)))
        sys.exit("the game did not play")
    if not found["data"]["state"]["coins"]:
        sys.exit("the finger did not reach the first coin")
    if found["data"]["pauses"] != 1:
        sys.exit("the game did not stop while another application was in front")
    # The launcher shows for a moment before the game is gone, so one change proves nothing.
    if drawn_after < 2:
        sys.exit("the game did not draw again after another application was in front")
    sound = found["data"]["sound"]
    if not (sound and sound["slowest_mix_ms"] > 0):
        sys.exit("the speakers never asked for sound")

    for _ in range(SECONDS_TO_CLOSE):
        if not is_running():
            break
        time.sleep(1)
    else:
        sys.exit("the game did not close")
    start()
    time.sleep(5)
    if not is_running():
        sys.exit("the game did not start a second time")


if __name__ == "__main__":
    main()
