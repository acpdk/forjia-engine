"""Scores the answers of the trial: score.py FOLDER_WITH_FAULTS TRIAL_FOLDER [-v]"""
import json, os, sys

source, out = sys.argv[1:3]
verbose = "-v" in sys.argv
plan = json.load(open(f"{source}/plan.json"))


def numbers(value):
    if isinstance(value, bool) or value is None or isinstance(value, str):
        return None
    if isinstance(value, (int, float)):
        return [value]
    if isinstance(value, list) and all(isinstance(it, (int, float)) for it in value):
        return value
    return None


def mended(right, wrong, now):
    """Whether at most a quarter of the mistake is left."""
    a, b, c = map(numbers, (right, wrong, now))
    if right is None and c and not any(c):
        return True
    if a is None and b and right is None:
        a = [0] * len(b)
    if b is None and a and wrong is None:
        b = [0] * len(a)
    if a and b and c and len(a) == len(b) == len(c):
        far = lambda x, y: sum((p - q) ** 2 for p, q in zip(x, y)) ** 0.5
        return far(a, c) <= 0.25 * far(a, b) + 1e-6
    return right == now


total = {}
for name, (level, arm, n) in plan.items():
    path = f"{out}/{name}/answer.json"
    if not os.path.exists(path):
        continue
    faults = json.load(open(f"{source}/{level}/faults.json"))
    good = {it["id"]: it for it in json.load(open(f"{source}/{level}/level.json"))["entities"]}
    bad = {it["id"]: it for it in json.load(open(f"{source}/{level}/faulty.json"))["entities"]}
    claims = json.load(open(path))
    found, fixed, used = [], [], set()
    for fault in faults:
        ids = {fault["entity"], *fault.get("also_accept", [])}
        hits = [i for i, it in enumerate(claims) if (it["entity"] == fault["entity"] or it.get("add", {}).get("id") == fault["entity"])]
        hits = hits or [i for i, it in enumerate(claims) if it["entity"] in ids and i not in used]
        if not hits:
            continue
        found.append(fault["id"])
        used.update(hits)
        id = fault["entity"]
        ok = False
        for i in hits:
            it = claims[i]
            if fault["change"] == "add":
                ok |= bool(it.get("remove"))
            elif fault["change"] == "remove":
                ok |= "add" in it and mended(good[id]["position"], [v + 0.2 for v in good[id]["position"]], it["add"].get("position"))
            else:
                changed = [k for k in {*good[id], *bad[id]} if good[id].get(k) != bad[id].get(k)]
                now = {**bad[id], **it.get("set", {})}
                ok |= it["entity"] == id and all(mended(good[id].get(k), bad[id].get(k), now.get(k)) for k in changed)
        if ok:
            fixed.append(fault["id"])
    extra = [it for i, it in enumerate(claims) if i not in used]
    print(f"{level:7}{arm:7}{name} found {len(found)}/14 fixed {len(fixed)} other claims {len(extra)}")
    if verbose:
        print("   missed", [(f["id"], f["kind"], f["entity"]) for f in faults if f["id"] not in found], "not fixed", [f["entity"] for f in faults if f["id"] in found and f["id"] not in fixed])
        for it in extra:
            print("   other", it["entity"], it["what"][:200])
