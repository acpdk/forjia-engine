"""Plays the minimal game on a simulated iPhone, with a finger on the stick, and leaves it once for
the home screen.

    python3 scripts/play_ios.py Minimal.app

It runs on a Mac with Xcode and a simulated iPhone. Only a test of Xcode can move a finger there, so
`ios/Fingers.swift` does, in a program made here from the one that Xcode gives for it.
"""

import json
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GAME = "engine.forja.minimal"
FINGERS = "engine.forja.fingers"
OLDEST_IOS = "15.0"
# Where the engine draws the knob of the stick at its right end, in shares of the width of the screen
# from its lower left corner. Nothing else is this light there.
KNOB = (0.3 + 0.19, 0.3)
# The line at the bottom of an iPhone, in shares of the width.
BOTTOM_MARGIN = 34 / 393
LIGHT = 150
SECONDS_TO_PLAY = 600


# A simulated iPhone that has just started answers slowly.
def run(*command, limit=600, **options):
    command = [str(part) for part in command]
    return subprocess.run(command, check=True, stdout=subprocess.PIPE, timeout=limit, **options).stdout


def simctl(*command, **options):
    return run("xcrun", "simctl", *command, **options)


def numbers(version):
    """Of a version such as `18-5`."""
    return [int(part) for part in version.split("-")]


def simulated_iphone():
    """The first iPhone of the newest iOS installed that this Xcode knows how to test."""
    newest_known = run("xcrun", "--sdk", "iphonesimulator", "--show-sdk-version", text=True)
    newest_known = numbers(newest_known.strip().replace(".", "-"))
    systems = json.loads(simctl("list", "devices", "available", "-j"))["devices"]
    phones = [
        (numbers(system.rsplit("iOS-", 1)[1]), device["udid"], device["name"])
        for system, devices in systems.items() if "iOS-" in system
        for device in devices if device["name"].startswith("iPhone")
    ]
    newest = max(system for system, *_ in phones if system <= newest_known)
    found = next(phone for phone in phones if phone[0] == newest)
    print("playing on", found[2], "with iOS", ".".join(map(str, found[0])))
    return found[1]


def make_fingers(package, folder):
    """The test of `ios/Fingers.swift` in a program that Xcode can start, and how to start it."""
    sdk = run("xcrun", "--sdk", "iphonesimulator", "--show-sdk-path", text=True).strip()
    platform = run("xcrun", "--sdk", "iphonesimulator", "--show-sdk-platform-path", text=True).strip()
    developer = Path(platform, "Developer")
    runner = folder / "Fingers-Runner.app"
    shutil.copytree(developer / "Library/Xcode/Agents/XCTRunner.app", runner, symlinks=True)
    about = plistlib.loads((runner / "Info.plist").read_bytes())
    about |= {"CFBundleExecutable": "XCTRunner", "CFBundleIdentifier": FINGERS, "CFBundleName": "Fingers"}
    (runner / "Info.plist").write_bytes(plistlib.dumps(about))

    test = runner / "PlugIns/Fingers.xctest"
    test.mkdir(parents=True)
    (test / "Info.plist").write_bytes(plistlib.dumps({
        "CFBundleExecutable": "Fingers",
        "CFBundleIdentifier": f"{FINGERS}.test",
        "CFBundleName": "Fingers",
        "CFBundlePackageType": "BNDL",
        "MinimumOSVersion": OLDEST_IOS,
    }))
    libraries, frameworks = developer / "usr/lib", developer / "Library/Frameworks"
    run("xcrun", "--sdk", "iphonesimulator", "swiftc", "-sdk", sdk, "-target",
        f"arm64-apple-ios{OLDEST_IOS}-simulator", "-swift-version", "5", "-parse-as-library",
        "-module-name", "Fingers", "-emit-library", "-Xlinker", "-bundle", "-F", frameworks,
        "-I", libraries, "-L", libraries, "-o", test / "Fingers", ROOT / "ios/Fingers.swift")
    for part in (test, runner):
        run("codesign", "--force", "--sign", "-", part)

    places = "__PLATFORMS__/iPhoneSimulator.platform/Developer"
    target = {
        "TestBundlePath": "__TESTHOST__/PlugIns/Fingers.xctest",
        "TestHostPath": str(runner),
        "UITargetAppPath": str(package),
        "TestHostBundleIdentifier": FINGERS,
        "IsUITestBundle": True,
        "IsXCTRunnerHostedTestBundle": True,
        "ProductModuleName": "Fingers",
        "SystemAttachmentLifetime": "deleteOnSuccess",
        "TestingEnvironmentVariables": {
            "DYLD_FRAMEWORK_PATH": f"{places}/Library/Frameworks:{places}/Library/PrivateFrameworks",
            "DYLD_LIBRARY_PATH": f"{places}/usr/lib",
        },
    }
    settings = folder / "fingers.xctestrun"
    settings.write_bytes(plistlib.dumps({"Fingers": target, "__xctestrun_metadata__": {"FormatVersion": 1}}))
    return settings


class Screen:
    """A picture of the screen, as `simctl` writes it: four bytes for each pixel."""

    def __init__(self, phone, folder):
        path = folder / "screen.bmp"
        simctl("io", phone, "screenshot", "--type=bmp", path, stderr=subprocess.DEVNULL)
        data = path.read_bytes()
        start, = struct.unpack_from("<I", data, 10)
        self.width, height, _, self.bits = struct.unpack_from("<iiHH", data, 18)
        self.height, self.is_upward = abs(height), height > 0
        self.pixels = data[start:]

    def pixel(self, x, from_bottom):
        row = from_bottom if self.is_upward else self.height - 1 - from_bottom
        size = self.bits // 8
        start = row * ((self.width * size + 3) // 4 * 4) + x * size
        return self.pixels[start : start + 3]

    def shows_knob(self):
        x, y = KNOB
        return min(self.pixel(round(x * self.width), round((y + BOTTOM_MARGIN) * self.width))) > LIGHT

    def middle(self):
        """The middle rows, away from the clock of the system."""
        return self.pixels[len(self.pixels) // 4 : len(self.pixels) // 4 * 3]


class Fingers:
    """The test that moves the finger, and the step it says it is in."""

    def __init__(self, phone, settings):
        self.step = None
        self.lines = []
        command = ["xcodebuild", "test-without-building", "-xctestrun", settings, "-destination",
                   f"id={phone}"]
        self.process = subprocess.Popen([str(it) for it in command], stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, text=True)
        threading.Thread(target=self._listen, daemon=True).start()

    def _listen(self):
        for line in self.process.stdout:
            self.lines.append(line)
            if line.startswith("STEP "):
                self.step = line.split()[1]

    def is_moving(self):
        return self.process.poll() is None

    def wait_for(self, step, limit):
        end = time.monotonic() + limit
        while self.step != step and self.is_moving() and time.monotonic() < end:
            time.sleep(0.5)
        return self.step == step


def play(phone, package, folder):
    """The answer of the game, and in how many pictures of each step it drew with the finger down."""
    fingers = Fingers(phone, make_fingers(package, folder))
    answer, errors = folder / "answer.json", folder / "errors.txt"
    drawn = {"ready": 0, "returned": 0}
    pictures = 0
    if fingers.wait_for("ready", SECONDS_TO_PLAY):
        simctl("launch", f"--stdout={answer}", f"--stderr={errors}", phone, GAME)
        before = None
        end = time.monotonic() + SECONDS_TO_PLAY
        while fingers.is_moving() and time.monotonic() < end:
            step = fingers.step
            now = Screen(phone, folder)
            pictures += 1
            if keep := __import__("os").environ.get("FORJA_KEEP"):  # TRY
                Path(keep).mkdir(exist_ok=True)  # TRY
                run("sips", "-Z", "900", "-s", "format", "jpeg", folder / "screen.bmp", "--out", f"{keep}/{pictures:03}-{step}.jpg")  # TRY
            if step in drawn and before and now.shows_knob() and now.middle() != before.middle():
                drawn[step] += 1
            before = now
    fingers.process.kill()
    text = answer.read_text() if answer.exists() else ""
    found = json.loads(text) if text.strip() else None
    print(json.dumps(found, indent=2), drawn, "in", pictures, "pictures")
    problem = problem_of(found, drawn)
    if problem:
        print("".join(fingers.lines[-150:]))
        print(errors.read_text() if errors.exists() else "the game wrote no errors")
    return problem


def problem_of(found, drawn):
    """What is wrong with the answer of the game, or nothing."""
    if not (found and found["ok"] and found["data"]["frames_shown"] > 0):
        return "the game did not play"
    data = found["data"]
    if not data["state"]["coins"]:
        return "the finger did not reach the first coin"
    if data["pauses"] != 1:
        return "the game did not stop while the home screen was in front"
    if not drawn["ready"]:
        return "the game and its stick were not seen under the finger"
    if not drawn["returned"]:
        return "the game did not draw again after the home screen was in front"
    if not (data["sound"] and data["sound"]["slowest_mix_ms"] > 0):
        return "the speakers never asked for sound"
    return None


def main():
    package = Path(sys.argv[1]).resolve()
    phone = simulated_iphone()
    simctl("bootstatus", phone, "-b")
    simctl("install", phone, package)
    with tempfile.TemporaryDirectory() as folder:
        problem = play(phone, package, Path(folder).resolve())
        if problem:
            sys.exit(problem)


if __name__ == "__main__":
    main()
