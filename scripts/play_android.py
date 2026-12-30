"""Plays the minimal game on the Android that `adb` reaches, with a finger on the stick, and leaves
it once for another application.

    python3 scripts/play_android.py minimal.apk
"""

import json
import re
import subprocess
import sys
import time

from phones import problem_of

GAME = "engine.forja.minimal"
SCREEN = "540x1200"
DOTS_PER_INCH = "210"
# Where the engine draws the knob of the stick at its right end. Nothing else is this light there.
KNOB = (267, 1000)
LIGHT = 150
SECONDS_TO_FINISH = 120
SECONDS_TO_CLOSE = 30
# Android moves the window into its place for a moment, which also changes the screen.
SECONDS_TO_SHOW = 3
# A slow emulator shows three pictures a second, and what the finger does a second later.
SECONDS_TO_ANSWER = 3
WORTH_READING = r" (SDL|System.err|InputDispatcher|AndroidRuntime|DEBUG|libc|vulkan)\b|forja|RustStd"
SECONDS_TO_START = 300
BOOT = "while [ \"$(getprop sys.boot_completed)\" != 1 ]; do sleep 1; done"


def adb(*command, limit=120):
    command = ["adb", *command]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, text=True, timeout=limit).stdout


def touch(action, x, y):
    adb("shell", "input", "touchscreen", "motionevent", action, str(round(x)), str(round(y)))


def screen():
    """Four bytes for each pixel, by rows."""
    command = ["adb", "exec-out", "screencap"]
    picture = subprocess.run(command, check=True, stdout=subprocess.PIPE, timeout=120).stdout
    width, height = map(int, SCREEN.split("x"))
    return picture[-width * height * 4 :]


def middle_of(pixels):
    """The middle rows, away from the clock and the buttons of the system."""
    return pixels[len(pixels) // 4 : len(pixels) // 4 * 3]


def shows_knob(pixels):
    x, y = KNOB
    start = (y * int(SCREEN.split("x")[0]) + x) * 4
    return min(pixels[start : start + 3]) > LIGHT


def screen_with_knob(is_there):
    """The screen once the knob is drawn, or once it is not, or as it is if that takes too long."""
    end = time.monotonic() + SECONDS_TO_ANSWER
    while shows_knob(pixels := screen()) != is_there and time.monotonic() < end:
        time.sleep(0.1)
    return pixels


def push_and_look(x, y, side):
    """Pushes the stick for two seconds or more. Whether the picture changed while the game ran, and
    whether the stick showed it."""
    # The last push may still be drawn.
    before = screen_with_knob(False)
    touch("DOWN", x, y)
    touch("MOVE", x + side, y)
    time.sleep(2)
    after = screen_with_knob(True)
    touch("UP", x, y)
    is_drawn = middle_of(after) != middle_of(before) and is_running()
    return is_drawn, shows_knob(after) and not shows_knob(before)


def answer():
    """What the game printed, or nothing while it plays."""
    text = adb("shell", f"run-as {GAME} cat files/answer.json 2>/dev/null || true")
    return json.loads(text) if text.strip() else None


def start():
    adb("shell", "am", "start", "-W", "-n", f"{GAME}/engine.forja.GameActivity")


def window_in_front():
    """Another one, such as a message of the system, would take the finger away from the game."""
    windows = adb("shell", "dumpsys", "window")
    return " ".join(line.strip() for line in windows.splitlines() if "mCurrentFocus" in line)


def close_messages():
    """Messages from before they were hidden stay. In each, Enter closes the application that did not
    answer, and Android starts the bars of the system again."""
    for _ in range(SECONDS_TO_CLOSE):
        if "Not Responding" not in window_in_front():
            return
        adb("shell", "input", "keyevent", "ENTER")
        time.sleep(1)
    sys.exit("a message of the system covers the screen")


def problem_seen(drawn_after, knobs_drawn):
    """What was wrong on the screen, or nothing."""
    # The launcher shows for a moment before the game is gone, so one change proves nothing.
    if drawn_after < 2:
        return "the game did not draw again after another application was in front"
    if not knobs_drawn:
        return "the stick was not drawn under the finger"
    return None


def is_running():
    return bool(adb("shell", f"pidof {GAME} || true").strip())


def main():
    adb("wait-for-device", "shell", BOOT, limit=SECONDS_TO_START)
    # On a slow computer the bars of the system may not answer in time, and a message about it would
    # cover the game. Without messages Android closes what does not answer, the game included.
    adb("shell", "settings", "put", "global", "hide_error_dialogs", "1")
    adb("install", "-r", sys.argv[1])
    close_messages()
    adb("logcat", "-c")
    # A processor draws here, and with fewer pixels it has time left for the finger.
    adb("shell", "wm", "size", SCREEN)
    # The bars of the system keep their share of the screen, because they push the stick away.
    adb("shell", "wm", "density", DOTS_PER_INCH)
    start()
    width, height = map(int, SCREEN.split("x"))
    shorter = min(width, height)
    # The stick is 0.3 from the lower left corner. The first coin is two seconds to the right.
    x, y = 0.3 * shorter, height - 0.3 * shorter
    end = time.monotonic() + SECONDS_TO_FINISH
    drawn_before = drawn_after = knobs_drawn = 0
    in_front = []
    # The game misses a finger that lands before its window is ready, so it lands again and again.
    while not (found := answer()) and time.monotonic() < end:
        is_drawn, is_knob_drawn = push_and_look(x, y, 0.5 * shorter)
        knobs_drawn += is_knob_drawn
        in_front.append(window_in_front())
        if drawn_before:
            drawn_after += is_drawn
        # The window also changes while the game loads. Only the stick proves that it plays, and
        # a game that does not play yet cannot count that it was hidden.
        elif is_drawn and is_knob_drawn:
            drawn_before = 1
            adb("shell", "input", "keyevent", "HOME")
            time.sleep(3)
            start()
            time.sleep(SECONDS_TO_SHOW)
    print(json.dumps(found, indent=2))
    # Without the stick it never went to another application, which is not a pause that failed.
    if found and found["ok"] and not drawn_before:
        problem = "the stick was never seen, so nothing was put in front"
    else:
        problem = problem_of(found) or problem_seen(drawn_after, knobs_drawn)
    if problem:
        print("in front after each push:", *in_front, sep="\n")
        print(adb("shell", f"run-as {GAME} cat files/errors.txt || true"))
        log = adb("logcat", "-d").splitlines()
        print("\n".join(line for line in log if re.search(WORTH_READING, line)))
        sys.exit(problem)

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
