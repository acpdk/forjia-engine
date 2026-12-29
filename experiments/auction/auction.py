"""Compares ways to share the time of a picture, from the tables of `auction`.

    python3 auction.py TABLE.jsonl... [--learn FOLDER] [--metric err|worst]
"""
import argparse, json, os
import numpy as np

SHARES = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5]
BUDGETS = [0.95, 0.9, 0.8, 0.7, 0.6, 0.5]


def read(path):
    """{frame: {bid: (ms, mistake)}} with times without noise, and how well the formula says them."""
    frames, before = {}, []
    for line in open(path):
        it = json.loads(line)
        if "bid" not in it:
            continue
        if it["bid"] == "before":
            before.append(it)
        else:
            frames.setdefault(it["frame"], {})[it["bid"]] = it
    return frames, before


def terms(bid):
    share, contact, shadows, mirrors = map(int, bid)
    pixels = SHARES[share] ** 2
    return [1, pixels, share > 0, pixels * (contact == 1), pixels * (shadows == 1),
            pixels * (mirrors == 1), pixels * (mirrors == 2)]


def fit(table):
    """What each thing costs: fixed, pixels, enlarging, and what each effect gives back."""
    bids = list(table)
    a = np.array([terms(b) for b in bids], float)
    y = np.array([table[b]["ms"] for b in bids])
    used = a.any(axis=0)
    found = np.zeros(a.shape[1])
    found[used] = np.linalg.lstsq(a[:, used], y, rcond=None)[0]
    found[3:] = np.minimum(found[3:], 0)
    return found, np.abs(a @ found - y).mean() / y.mean()


def front(costs, mistakes):
    """The bids that nothing beats, the best picture first."""
    order = sorted(costs, key=lambda b: (mistakes[b], costs[b]))
    kept, least = [], float("inf")
    for bid in order:
        if costs[bid] < least - 1e-9:
            kept.append(bid)
            least = costs[bid]
    return kept


def first_that_fits(bids, costs, limit):
    return next((b for b in bids if costs[b] <= limit), None) or min(bids, key=costs.get)


def main():
    options = argparse.ArgumentParser()
    options.add_argument("tables", nargs="+")
    options.add_argument("--learn")
    options.add_argument("--metric", default="err")
    options.add_argument("--effects", type=float, default=1.0, help="multiplies what the effects cost")
    options = options.parse_args()
    scenes = {}
    for path in options.tables:
        name = os.path.basename(path).removesuffix(".jsonl").removeprefix("table_")
        frames, before = read(path)
        biggest = max(map(len, frames.values()))
        frames = {k: v for k, v in frames.items() if len(v) == biggest}
        places = []
        for table in frames.values():
            found, wrong = fit(table)
            # The part of the effects moves between what they cost and the pixels, so that all is the same.
            found[3:] *= options.effects
            costs = {b: float(np.dot(terms(b), found)) for b in table}
            places.append((costs, {b: table[b][options.metric] for b in table}, found, wrong))
        scenes[name] = places
        whole = np.mean([p[0]["0000"] for p in places])
        found = np.mean([p[2] for p in places], axis=0) / whole * 100
        print(f"{name}: {len(places)} places, whole {whole:.0f} ms, formula wrong by {100 * np.mean([p[3] for p in places]):.1f} %")
        print("  percent of the time: fixed %.0f, pixels %.0f, enlarging %.0f; saves: contact %.1f, shadows %.1f, mirrors %.1f and %.1f" % tuple([*found[:3], *-found[3:]]))
        mean = lambda b: 1000 * np.mean([p[1][b] for p in places])
        alone = [b for b in ["0100", "0010", "0001", "0002", "1000", "2000", "3000", "4000", "5000"] if b in places[0][0]]
        print("  mistake x1000: " + ", ".join(f"{b} {mean(b):.1f}" for b in alone))
        old = [json.loads(json.dumps(b)) for b in before]
        whole_raw = [frames[b["frame"]]["0000"]["ms"] for b in old if b["frame"] in frames]
        old = [b for b in old if b["frame"] in frames]
        print(f"  four looks instead of nine: mistake {max(b['err'] for b in old):.1e}, steps of 255 {max(b['steps'] for b in old):.1e}, time {np.mean(whole_raw) / np.mean([b['ms'] for b in old]):.3f}")

    # One order for every scene: each time, what costs least mistake for each millisecond on average.
    every = [p for places in scenes.values() for p in places]
    def average(which, bid):
        # A scene without reflections ignores that part of the bid.
        values = [(p[which].get(bid) or p[which][bid[:3] + "0"], p[0]["0000"]) for p in every]
        return np.mean([v / (w if which == 0 else 1) for v, w in values])
    bids = max((p[0] for p in every), key=len)
    ladder = front({b: average(0, b) for b in bids}, {b: average(1, b) for b in bids})
    print("one ladder for all:", " ".join(ladder))
    print("\nmistake x1000 with each part of the whole time (* some places do not fit)")
    print(f"{'scene':12} {'way':8} " + " ".join(f"{b:>7}" for b in BUDGETS))
    for name, places in scenes.items():
        in_scene = lambda b: b if b in places[0][0] else b[:3] + "0"
        costs = {b: np.mean([p[0][b] for p in places]) for b in places[0][0]}
        mistakes = {b: np.mean([p[1][b] for p in places]) for b in places[0][0]}
        lists = {
            "pixels": lambda p: [b for b in p[0] if b[1:] == "000"],
            "ladder": lambda p: list(dict.fromkeys(map(in_scene, ladder))),
            "scene": lambda p: front(costs, mistakes),
            "place": lambda p: front(p[0], p[1]),
        }
        for way, bids_of in lists.items():
            cells = []
            for budget in BUDGETS:
                total, fits = 0, True
                for p in places:
                    limit = budget * p[0]["0000"]
                    chosen = first_that_fits(sorted(bids_of(p), key=lambda b: p[1][b]) if way == "pixels" else bids_of(p), p[0], limit)
                    total += p[1][chosen] / len(places)
                    fits &= p[0][chosen] <= limit
                cells.append(f"{1000 * total:6.1f}{' ' if fits else '*'}")
            print(f"{name:12} {way:8} " + " ".join(cells))
        if options.learn:
            timed = lambda bids, costs: [[b, costs[b]] for b in bids]
            pixels = [f"{i}000" for i in range(6)]
            learnt = {
                "costs": [timed(costs, costs)],
                "pixels": [timed(front({b: costs[b] for b in pixels}, mistakes), costs)],
                "ladder": [timed(list(dict.fromkeys(map(in_scene, ladder))), costs)],
                "auction": [timed(front(p[0], p[1]), p[0]) for p in places],
            }
            json.dump(learnt, open(os.path.join(options.learn, name + ".json"), "w"))


main()
