#!/usr/bin/env python3
"""Checks how old the crates of Cargo.lock are, with the dates of the crates.io index.

    check_crates.py age --since REV   fails when a version added since REV is younger than 7 days
    check_crates.py outdated          fails when a direct dependency has had a newer stable release
                                      for more than 30 days

Needs git, cargo and the network.
"""

import argparse
import json
import re
import subprocess
import sys
import urllib.request
from datetime import date, datetime, timedelta, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
WAIT = timedelta(days=7)
GRACE = timedelta(days=30)
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
INDEX = "https://index.crates.io"
STABLE = re.compile(r"(\d+)\.(\d+)\.(\d+)(?:\+.*)?")

# Versions let in before the wait, `(name, version): "RUSTSEC-YYYY-NNNN"`, the advisory each fixes.
EARLY = {}
# Crates kept below a version, `name: (version, review day, reason)`. From that day the check fails.
HELD = {}


def output(*command):
    return subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, check=True, text=True).stdout


def locked(lock):
    """The crates.io packages of a lock file, as (name, version)."""
    found = set()
    for block in re.split(r"^\[\[", lock, flags=re.M)[1:]:
        field = dict(re.findall(r'^(name|version|source) = "(.*)"$', block, re.M))
        if field.get("source") == REGISTRY:
            found.add((field["name"], field["version"]))
    return found


def index_path(name):
    name = name.lower()
    if len(name) < 4:
        return f"{len(name)}/{name[0]}/{name}" if len(name) == 3 else f"{len(name)}/{name}"
    return f"{name[:2]}/{name[2:4]}/{name}"


def releases(name):
    """Every release of a crate, as the index describes it."""
    request = urllib.request.Request(
        f"{INDEX}/{index_path(name)}", headers={"User-Agent": "check-crates"}
    )
    with urllib.request.urlopen(request, timeout=30) as answer:
        return [json.loads(line) for line in answer.read().decode().splitlines()]


def published(release):
    return datetime.fromisoformat(release["pubtime"].replace("Z", "+00:00"))


def stable(version):
    """The numbers of a stable version, to compare, or None."""
    match = STABLE.fullmatch(version)
    return tuple(map(int, match.groups())) if match else None


def young_problem(name, version, listed, now):
    """Why `version` may not enter the lock yet, or None."""
    release = next((item for item in listed if item["vers"] == version), None)
    if release is None:
        return f"{name} {version} is not on crates.io"
    is_young = now - published(release) < WAIT
    if is_young and (name, version) not in EARLY:
        return f"{name} {version} is younger than {WAIT.days} days; wait, or list it in EARLY"
    return None


def outdated_problem(name, version, listed, now):
    """The newer stable release of `name` that has been out for too long, or None."""
    current = stable(version.split("-")[0])
    ceiling = stable(HELD[name][0]) if name in HELD else None
    newer = [
        item["vers"]
        for item in listed
        if not item["yanked"]
        and (number := stable(item["vers"]))
        and number > current
        and (ceiling is None or number < ceiling)
        and now - published(item) > GRACE
    ]
    if not newer:
        return None
    latest = max(newer, key=stable)
    return f"{name} {version}: {latest} has been out for more than {GRACE.days} days"


def check_age(since, now):
    lock = locked((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    base = output("git", "merge-base", since, "HEAD").strip()
    added = lock - locked(output("git", "show", f"{base}:Cargo.lock"))
    found = [f"{name} {version} is in EARLY but not in Cargo.lock; remove it"
             for name, version in EARLY.keys() - lock]
    found += filter(None, (young_problem(*crate, releases(crate[0]), now) for crate in sorted(added)))
    return found, f"{len(added)} new crate versions, all old enough"


def direct_dependencies():
    """The crates.io crates that the packages of the workspace name, with their locked versions."""
    data = json.loads(output("cargo", "metadata", "--format-version", "1", "--locked"))
    packages = {package["id"]: package for package in data["packages"]}
    members = set(data["workspace_members"])
    used = {dep["pkg"] for node in data["resolve"]["nodes"] if node["id"] in members
            for dep in node["deps"]}
    return sorted((packages[item]["name"], packages[item]["version"]) for item in used
                  if packages[item]["source"] == REGISTRY)


def check_outdated(now):
    direct = direct_dependencies()
    found = [f"{name}: its hold ended on {until}; review it" for name, (_, until, _) in HELD.items()
             if date.fromisoformat(until) <= now.date()]
    found += filter(None, (outdated_problem(*crate, releases(crate[0]), now) for crate in direct))
    return found, f"{len(direct)} direct dependencies, all up to date"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("age").add_argument("--since", required=True)
    commands.add_parser("outdated")
    options = parser.parse_args()
    now = datetime.now(timezone.utc)
    found, fine = check_age(options.since, now) if options.command == "age" else check_outdated(now)
    print("\n".join(found) or f"{options.command}: {fine}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
