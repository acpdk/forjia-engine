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

from phones import ROOT, problem_of

GAME = "engine.forja.minimal"
FINGERS = "engine.forja.fingers"
OLDEST_IOS = "15.0"
# Where only the knob of the stick at its right end is drawn, and the ground above the stick, in
# shares of the width of the screen from its lower left corner. The home screen and the one that iOS
# shows while a game starts are not light in one and dark in the other.
KNOB = (0.3 + 0.24, 0.3)
GROUND = (0.3, 0.3 + 0.27)
# The line at the bottom of an iPhone, in shares of the width.
BOTTOM_MARGIN = 34 / 393
LIGHT = 150
ENOUGH_PICTURES = 2
# A guard this high never catches the player, so a slow Mac has time to take its pictures, and a last
# coin there waits for a finger that pushes up. Winning ends the game.
SAFE_HEIGHT = 2
LAST_COIN = [5, 0, 0]
SECONDS_TO_PLAY = 600


# A simulated iPhone that has just started answers slowly.
def run(*command, limit=600, **options):
    command = [str(part) for part in command]
    done = subprocess.run(command, capture_output=True, timeout=limit, **options)
    if done.returncode:
        raise RuntimeError(f"{' '.join(command)}: {done.stdout} {done.stderr}")
    return done.stdout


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


def make_harmless(package):
    """Changes the scene so that the game lasts until the finger wins it."""
    path = package / "scenes/arena.json"
    scene = json.loads(path.read_text())
    entities = {entity["id"]: entity for entity in scene["entities"]}
    entities["guard"]["position"][1] = SAFE_HEIGHT
    entities["coin_3"]["position"] = LAST_COIN
    path.write_text(json.dumps(scene))
    run("codesign", "--force", "--sign", "-", package)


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
            "SEEN": str(folder),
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
        simctl("io", phone, "screenshot", "--type=bmp", path)
        data = path.read_bytes()
        start, = struct.unpack_from("<I", data, 10)
        self.width, height, _, self.bits = struct.unpack_from("<iiHH", data, 18)
        self.height, self.is_upward = abs(height), height > 0
        self.pixels = data[start:]

    def light(self, place):
        """Of the darkest colour of a pixel."""
        x, from_bottom = round(place[0] * self.width), round((place[1] + BOTTOM_MARGIN) * self.width)
        row = from_bottom if self.is_upward else self.height - 1 - from_bottom
        size = self.bits // 8
        start = row * ((self.width * size + 3) // 4 * 4) + x * size
        return min(self.pixels[start : start + 3])

    def shows_stick(self):
        return self.light(KNOB) > LIGHT > self.light(GROUND)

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


def watch(fingers, phone, folder):
    """How many different pictures of the game, with the stick under the finger, each step had."""
    drawn = {"ready": set(), "returned": set()}
    end = time.monotonic() + SECONDS_TO_PLAY
    while fingers.is_moving() and fingers.step != "finished" and time.monotonic() < end:
        step = fingers.step
        screen = Screen(phone, folder)
        print("SHOT", step, time.strftime("%H:%M:%S"), screen.shows_stick(), flush=True)  # TRY
        shoot(screen, step, folder)  # TRY
        if step in drawn and screen.shows_stick():
            drawn[step].add(hash(screen.middle()))
            if len(drawn[step]) >= ENOUGH_PICTURES:
                # The finger looks for this file.
                (folder / step).touch()
    return {step: len(pictures) for step, pictures in drawn.items()}


def play(phone, package, folder):
    """What went wrong, or nothing."""
    # What the game writes goes to a file of the phone: `simctl launch --console` ends with nothing
    # written when the game does.
    home = Path(simctl("getenv", phone, "SIMULATOR_SHARED_RESOURCES_DIRECTORY", text=True).strip(), "tmp")
    answer, errors = home / "answer.json", home / "errors.txt"
    for old in (answer, errors):
        old.unlink(missing_ok=True)
    fingers = Fingers(phone, make_fingers(package, folder))
    problem = "the game was not tried until the end"
    try:
        if not fingers.wait_for("ready", SECONDS_TO_PLAY):
            return "the test that moves the finger did not start"
        simctl("launch", f"--stdout={answer}", f"--stderr={errors}", phone, GAME)
        drawn = watch(fingers, phone, folder)
        text = answer.read_text() if answer.exists() else ""
        print(text, drawn)
        problem = problem_of(json.loads(text) if text else None)
        if not problem and min(drawn.values()) < ENOUGH_PICTURES:
            problem = "the game and its stick were not seen under the finger"
        return problem
    finally:
        fingers.process.kill()
        import os  # TRY
        os.system(f"find ~/Library/Developer/CoreSimulator/Devices/{phone} -name answer.json -o -name errors.txt; ls -la '{home}'")  # TRY
        for words in ("eventMessage CONTAINS \"exited with context\"", "eventMessage CONTAINS \"termination reported\"", "process == \"minimal\" AND (messageType == error OR messageType == fault)", "process == \"ReportCrash\""):  # TRY
            os.system(f"echo '==== {words}'; xcrun simctl spawn {phone} log show --last 15m --style compact --predicate '{words}' | grep -v 'spelling' | cut -c1-500 | tail -n 40")  # TRY
        os.system("find ~/Library/Logs/DiagnosticReports ~/Library/Developer/CoreSimulator -name '*.ips' | head; find ~/Library/Logs/DiagnosticReports -name 'minimal*' -exec head -c 9000 {} ';'")  # TRY
        if problem:
            print("".join(fingers.lines[-150:]))
            print(errors.read_text() if errors.exists() else "the game wrote no errors")


N = iter(range(999))  # TRY
def shoot(screen, step, folder):  # TRY
    if keep := __import__("os").environ.get("FORJA_KEEP"):  # TRY
        Path(keep).mkdir(exist_ok=True)  # TRY
        subprocess.Popen(["sips", "-Z", "900", "-s", "format", "jpeg", shutil.copy(folder / "screen.bmp", f"{folder}/{(n := next(N))}.bmp"), "--out", f"{keep}/{n:03}-{step}-{screen.shows_stick()}.jpg"])  # TRY


def main():
    package = Path(sys.argv[1]).resolve()
    phone = simulated_iphone()
    simctl("bootstatus", phone, "-b")
    make_harmless(package)
    simctl("install", phone, package)
    with tempfile.TemporaryDirectory() as folder:
        problem = play(phone, package, Path(folder).resolve())
        if problem:
            sys.exit(problem)


if __name__ == "__main__":
    main()
