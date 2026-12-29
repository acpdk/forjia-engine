"""Sums up what `auction --live` wrote.  python3 live.py FILE BUDGET_IN_MS"""
import json, sys
import numpy as np

lines = [json.loads(line) for line in open(sys.argv[1])]
budget = float(sys.argv[2])
# The first pictures wait for the driver.
rows = [it for it in lines if it.get("frame", 0) >= 30 and "ms" in it]
whole = {it["frame"]: it["ms"] for it in rows if it["way"] == "whole"}
walk = [it["jump"] for it in lines if it.get("way") == "walk"]
print(f"{len(whole)} pictures, whole {np.median(list(whole.values())):.0f} ms; what changes from one to the next, x1000: {1000 * np.median(walk):.0f}")
print("way      late%  late>1.2  p99/budget  mistake  worst  changes  jump  largest  share")
for way in dict.fromkeys(it["way"] for it in rows):
    mine = [it for it in rows if it["way"] == way]
    times = np.array([it["ms"] for it in mine]) / budget
    of = lambda key: np.array([it[key] for it in mine if key in it])
    jumps = of("jump") if len(of("jump")) else np.zeros(1)
    print(f"{way:8} {100 * (times > 1).mean():5.1f} {100 * (times > 1.2).mean():8.1f} {np.percentile(times, 99):10.2f} "
          f"{1000 * of('err').mean():8.1f} {1000 * of('worst').mean():6.0f} {sum(it['changed'] for it in mine):7} "
          f"{1000 * jumps.mean():6.1f} {1000 * jumps.max():7.1f} {of('share').mean():7.2f}")
for it in lines:
    if it.get("way") == "told" and "-v" in sys.argv:
        print(json.dumps(it["told"], indent=1))
