"""Says which tests of Windows take much longer than in the last runs of `main`.

    python3 scripts/slow_tests.py OWNER/REPOSITORY RUN

It reads, with `gh`, what `test_together.py` wrote in the run RUN of `ci-platforms` and in those before it. A
program with tests is slow if it takes over `TIMES` times as long as in any of the `RUNS` before but one: some
computers of GitHub take twice as long as others, and one of those runs may have had bad luck. Runs that were cut
do not count as those before. The exit code is 1 if there is one, or if the run was cut before its end, because nobody
knows then what was left.
"""

import functools
import json
import re
import subprocess
import sys

RUNS = 8
# A program is compared when at least this many of them have it.
LEAST_RUNS = 4
TIMES = 2.5
# Shorter ones change more from one run to the next.
LEAST_SECONDS = 60
JOB = "ci-platforms (windows-2025)"


def times_in(log):
    """Seconds of each program. Those with the same name are added."""
    times = {}
    for name, seconds in re.findall(r" ([\w-]+)-[0-9a-f]{16}: (?:ok|FAILED with -?\d+) in (\d+) s\r?$", log, re.M):
        times[name] = times.get(name, 0) + int(seconds)
    return times


def slow_ones(now, before):
    """The programs that are slow now, with their seconds and the most that is usual, from the slowest."""
    found = []
    for name, seconds in now.items():
        others = sorted(times[name] for times in before if name in times)
        if len(others) < LEAST_RUNS or seconds < LEAST_SECONDS:
            continue
        usual = max(others[-2], 1)
        if seconds > TIMES * usual:
            found.append((name, seconds, usual))
    return sorted(found, key=lambda it: it[2] / it[1])


@functools.cache
def asking():
    """The command that asks GitHub. A log has colours, which a newer `gh` only gives with an option that older ones
    do not know."""
    command, option = ["gh", "api"], "--allow-escape-sequences"
    known = subprocess.run([*command, "--help"], capture_output=True, text=True, check=True).stdout
    return [*command, option] if option in known else command


def ask(path):
    return subprocess.run([*asking(), path], stdout=subprocess.PIPE, check=True).stdout.decode(errors="replace")


def windows_of(repository, run):
    """How the job of Windows ended and the times in its log."""
    jobs = json.loads(ask(f"repos/{repository}/actions/runs/{run}/jobs?per_page=100"))["jobs"]
    job = next((it for it in jobs if it["name"] == JOB and it["steps"]), None)
    if job is None:
        return None, {}
    return job["conclusion"], times_in(ask(f"repos/{repository}/actions/jobs/{job['id']}/logs"))


def main():
    repository, run = sys.argv[1], int(sys.argv[2])
    path = f"repos/{repository}/actions/workflows/ci-platforms.yml/runs?branch=main&event=push&status=completed"
    runs = [it["id"] for it in json.loads(ask(f"{path}&per_page=50"))["workflow_runs"] if it["id"] < run]
    ending, now = windows_of(repository, run)
    before = []
    for other in runs:
        ended, times = windows_of(repository, other)
        # One that was cut was slow itself, so it does not say what is usual.
        if times and ended != "cancelled":
            before.append(times)
        if len(before) == RUNS:
            break
    slow = slow_ones(now, before)
    for name, seconds, usual in slow:
        print(f"{name}: {seconds} s, and {usual} s is usual")
    was_cut = ending == "cancelled"
    if was_cut:
        print(f"The job was cut after {len(now)} programs; the last whole one had {len(before[0]) if before else 0}")
    print(f"{len(slow)} of {len(now)} programs are slow")
    sys.exit(1 if slow or was_cut else 0)


if __name__ == "__main__":
    main()
