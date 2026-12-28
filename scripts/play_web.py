"""Plays a package of `package_web.py` in a browser without a window, and prints the answer of the game.

    python3 scripts/play_web.py FOLDER [--hold KEY:FROM:TO]... [--finger X,Y,TO_X,TO_Y:FROM:TO]... \\
        [--picture FILE.png] [--size WIDTHxHEIGHT] [--limit SECONDS] [-- run scenes/arena.json ...]

It exits as the program of the game would: 0 when the answer is good. Without a command after `--` the
game does the one of its package; `play` only ends with the game, or with `--ticks N`.

KEY is the `KeyboardEvent.code` of a key, such as `ArrowRight`, `KeyD` or `Space`. A finger lands at X,Y
and moves at once to TO_X,TO_Y, from 0 to 1 across and down the page. FROM and TO are seconds since the
game is shown. The picture is the last one of the game. What the browser complains about goes to the
error output.

It needs Linux or macOS and Chrome or Chromium, from the variable CHROME or the usual places. A software
driver draws: slowly, and the same on every computer.
"""

import argparse
import base64
import fcntl
import functools
import http.server
import json
import os
import select
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
from pathlib import Path

BROWSERS = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/opt/pw-browsers/chromium"]
OPTIONS = ["--headless=new", "--remote-debugging-pipe", "--no-first-run", "--mute-audio",
           "--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader"]
# With its other software drivers, Chrome has no memory that a canvas and its own pictures can share.
OPTIONS += ["--use-angle=gl-egl", "--ignore-gpu-blocklist"] if sys.platform == "linux" else []
ANSWER = "JSON.stringify(globalThis.forjaAnswered ?? null)"
IS_READY = "document.querySelector('canvas[data-ready]') !== null"
HIDE_BUTTON = "document.querySelector('button').hidden = true"
SECONDS_BETWEEN_LOOKS = 0.05
SECONDS_TO_ANSWER = 60


class Server(http.server.SimpleHTTPRequestHandler):
    extensions_map = http.server.SimpleHTTPRequestHandler.extensions_map | {
        ".js": "text/javascript", ".wasm": "application/wasm"}

    def log_message(self, *_):
        pass


class Browser:
    """Chrome, told what to do through two pipes: one JSON object after another, each ended by a 0."""

    def __init__(self, program, profile):
        theirs_in, self.orders = os.pipe()
        self.answers, theirs_out = os.pipe()
        # Chrome reads from 3 and writes to 4, which may be some of these.
        ends = [fcntl.fcntl(end, fcntl.F_DUPFD, 10) for end in (theirs_in, theirs_out)]

        def place():
            os.dup2(ends[0], 3)
            os.dup2(ends[1], 4)

        # Chrome refuses to protect itself when root runs it, as in a container.
        root = ["--no-sandbox"] if os.geteuid() == 0 else []
        command = [program, *OPTIONS, *root, f"--user-data-dir={profile}", "about:blank"]
        self.process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL, pass_fds=(3, 4, *ends),
                                        preexec_fn=place)
        for end in (theirs_in, theirs_out, *ends):
            os.close(end)
        self.last, self.session, self.rest = 0, None, b""

    def ask(self, method, **parameters):
        self.last += 1
        order = {"id": self.last, "method": method, "params": parameters}
        if self.session:
            order["sessionId"] = self.session
        os.write(self.orders, json.dumps(order).encode() + b"\0")
        end = time.monotonic() + SECONDS_TO_ANSWER
        while time.monotonic() < end:
            message = self.next_message(end)
            if message.get("id") == self.last:
                if "error" in message:
                    sys.exit(f"the browser refused {method}: {message['error']['message']}")
                return message["result"]
            complain(message)
        sys.exit(f"the browser did not answer {method}")

    def next_message(self, end):
        while b"\0" not in self.rest:
            if not select.select([self.answers], [], [], max(0, end - time.monotonic()))[0]:
                return {}
            received = os.read(self.answers, 1 << 20)
            if not received:
                sys.exit("the browser closed")
            self.rest += received
        message, self.rest = self.rest.split(b"\0", 1)
        return json.loads(message)

    def value_of(self, expression):
        answer = self.ask("Runtime.evaluate", expression=expression, awaitPromise=True)
        if "exceptionDetails" in answer:
            sys.exit(f"the page failed: {answer['result'].get('description')}")
        return answer["result"].get("value")

    def close(self):
        self.process.terminate()
        self.process.wait()


def complain(message):
    """Shows the errors and warnings of the page."""
    details = message.get("params", {})
    if message.get("method") == "Runtime.exceptionThrown":
        error = details["exceptionDetails"]
        print(error.get("exception", {}).get("description", error["text"]), file=sys.stderr)
    elif message.get("method") == "Runtime.consoleAPICalled" and details["type"] in ("error", "warning"):
        print(*(it.get("value", it.get("description")) for it in details["args"]), file=sys.stderr)
    elif message.get("method") == "Log.entryAdded" and details["entry"]["level"] == "error":
        print(details["entry"]["text"], details["entry"].get("url", ""), file=sys.stderr)


def presses(options):
    """What to do and when, in order: (seconds, method, parameters)."""
    found = []
    for hold in options.hold:
        key, start, end = hold.rsplit(":", 2)
        for kind, at in (("rawKeyDown", start), ("keyUp", end)):
            found.append((float(at), "Input.dispatchKeyEvent", {"type": kind, "code": key, "key": key}))
    width, height = options.size
    for finger in options.finger:
        places, start, end = finger.split(":")
        x, y, to_x, to_y = map(float, places.split(","))
        points = [{"x": x * width, "y": y * height}, {"x": to_x * width, "y": to_y * height}]
        for kind, at, touching in (("touchStart", start, points[:1]), ("touchMove", start, points[1:]),
                                   ("touchEnd", end, [])):
            found.append((float(at), "Input.dispatchTouchEvent", {"type": kind, "touchPoints": touching}))
    return sorted(found, key=lambda it: it[0])


def play(browser, address, options):
    """The answer of the game, or nothing when it takes longer than the limit."""
    target = browser.ask("Target.createTarget", url="about:blank")["targetId"]
    browser.session = browser.ask("Target.attachToTarget", targetId=target, flatten=True)["sessionId"]
    for domain in ("Runtime", "Log", "Page"):
        browser.ask(f"{domain}.enable")
    width, height = options.size
    browser.ask("Emulation.setDeviceMetricsOverride", width=width, height=height, deviceScaleFactor=1,
                mobile=bool(options.finger))
    if options.finger:
        browser.ask("Emulation.setTouchEmulationEnabled", enabled=True)
    browser.ask("Page.navigate", url=address)

    waiting = presses(options)
    end, shown = time.monotonic() + options.limit, None
    while time.monotonic() < end:
        if answer := json.loads(browser.value_of(ANSWER) or "null"):
            return answer
        if shown is None and browser.value_of(IS_READY):
            shown = time.monotonic()
        while shown and waiting and time.monotonic() - shown >= waiting[0][0]:
            _, method, parameters = waiting.pop(0)
            browser.ask(method, **parameters)
        time.sleep(SECONDS_BETWEEN_LOOKS)
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--hold", action="append", default=[], metavar="KEY:FROM:TO")
    parser.add_argument("--finger", action="append", default=[], metavar="X,Y,TO_X,TO_Y:FROM:TO")
    parser.add_argument("--picture", type=Path)
    parser.add_argument("--size", default="960x540", type=lambda it: tuple(map(int, it.split("x"))))
    parser.add_argument("--limit", type=float, default=120, help="seconds to wait for the answer")
    parser.usage = "%(prog)s FOLDER [options] [-- command for the game, instead of its own]"
    # Taken apart here: before Python 3.13 `argparse` refuses an optional list after other options.
    given = sys.argv[1:]
    end = given.index("--") if "--" in given else len(given)
    options, command = parser.parse_args(given[:end]), given[end + 1 :]
    if not (options.folder / "files.json").is_file():
        sys.exit(f"{options.folder} is not a package of package_web.py")
    program = os.environ.get("CHROME") or next(filter(None, map(shutil.which, BROWSERS)), None)
    if not program:
        sys.exit("no Chrome or Chromium found; write its path in the variable CHROME")

    handler = functools.partial(Server, directory=options.folder)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    query = urllib.parse.urlencode([("argument", it) for it in command])
    address = f"http://127.0.0.1:{server.server_port}/?{query}"
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as profile:
        browser = Browser(program, profile)
        try:
            answer = play(browser, address, options)
            if answer and options.picture:
                browser.value_of(HIDE_BUTTON)
                picture = browser.ask("Page.captureScreenshot", format="png")["data"]
                options.picture.write_bytes(base64.b64decode(picture))
        finally:
            browser.close()
    if not answer:
        sys.exit(f"the game did not answer in {options.limit:g} seconds; `play` needs `--ticks N`")
    print(answer["text"])
    sys.exit(answer["code"])


if __name__ == "__main__":
    main()
