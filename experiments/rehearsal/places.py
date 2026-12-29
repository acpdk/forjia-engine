"""Whether rehearsals find the places that are too slow at any resolution: places.py OUT_FOLDER [PREFIX]

Each place is a square of 9 metres. A picture is too slow when it takes more than 1.6 middle times.
"""
import glob, statistics, sys
from collections import defaultdict

folder, prefix = sys.argv[1], (sys.argv[2:] or [""])[0]


def rows(kind):
    files = [f for f in glob.glob(f"{folder}/lava-{kind}-{prefix}[0-9]*.txt") if "ratio" not in f]
    return [[float(it) for it in line.split(",")] for f in sorted(files) for line in open(f)]


def place(row):
    return int(row[1] // 9), int(row[2] // 9)


train, test = rows("train"), rows("test")
limit = 1.6 * statistics.median(r[4] for r in train)
seen = defaultdict(list)
for r in train:
    seen[place(r)].append(r[4] > limit)
# Those with the largest share of slow pictures.
order = sorted((p for p in seen if len(seen[p]) >= 4), key=lambda p: -statistics.mean(seen[p]))
limit = 1.6 * statistics.median(r[4] for r in test)
slow = [place(r) for r in test if r[4] > limit]
print(f"{len(seen)} places seen, {len(slow)} slow pictures of {len(test)} in the new plays")
for count in (3, 5, 10, 15):
    top = set(order[:count])
    found, walked = sum(p in top for p in slow) / len(slow), sum(place(r) in top for r in test) / len(test)
    print(f"the {count} worst places have {found:.0%} of the slow pictures and {walked:.0%} of all")
