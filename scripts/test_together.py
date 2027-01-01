#!/usr/bin/env python3
"""Runs every test of the workspace as `cargo test --workspace` does, but with several of its programs
at the same time: `python3 scripts/test_together.py`.

On Windows without a graphics card the tests of one program take turns to draw, as `turns.rs` of
forja-render says, so one program after another leaves most of the processor without work."""

import json
import os
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

import windows_driver
from phones import ROOT


def programs_of(messages):
    """The programs with tests, and the folder in which Cargo runs each."""
    messages = [json.loads(line) for line in messages.splitlines() if line.startswith(b"{")]
    tests = [it for it in messages if it.get("executable") and it["profile"]["test"]]
    return [(it["executable"], Path(it["manifest_path"]).parent) for it in tests]


def run(program, folder):
    start = time.monotonic()
    environment = {**os.environ, "CARGO_MANIFEST_DIR": str(folder)}
    done = subprocess.run([windows_driver.beside(program)], cwd=folder, env=environment, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, check=False)
    return done.returncode, done.stdout.decode(errors="replace"), time.monotonic() - start


def main():
    cargo = ["cargo", "test", "--workspace", "--locked"]
    built = subprocess.run([*cargo, "--no-run", "--message-format=json-render-diagnostics"],
                           cwd=ROOT, stdout=subprocess.PIPE, check=True)
    programs = programs_of(built.stdout)
    failed = []
    with ThreadPoolExecutor(os.cpu_count()) as pool:
        running = {pool.submit(run, *it): it[0] for it in programs}
        for done in as_completed(running):
            code, said, seconds = done.result()
            name = Path(running[done]).stem
            print(f"{name}: {'ok' if code == 0 else f'FAILED with {code}'} in {seconds:.0f} s", flush=True)
            if code != 0:
                failed.append(name)
                print(said, flush=True)
    subprocess.run([*cargo, "--doc"], cwd=ROOT, check=True)
    if failed or not programs:
        sys.exit(f"{len(failed)} of {len(programs)} programs with tests failed: {', '.join(failed)}")
    print(f"{len(programs)} programs with tests passed")


if __name__ == "__main__":
    main()
