"""Faults that the author of the engine's eyes put to tune them. They are not the ones of the trial."""
import json, sys
folder, out = sys.argv[1:3]
OWN = {"market": [("column_7", "position", [0.06, 0, 0]), ("fruit_33", "position", [0, 0.08, 0]), ("chain_3", "position", [0, 0.05, 0]),
                  ("bench_back_4", "rotation", [0, 8, 0]), ("bust_2", "size", [0, 0.2, 0]), ("statue_4", "rotation", [0, 30, 0]),
                  ("lantern_5", "color", [0, 0.3, 0]), ("coin_6", "position", [0.3, 0, 0]), ("bench_seat_6", "position", [0, 0.05, 0.05])],
       "house": [("chair_leg_9", "position", [0, 0.05, 0]), ("cup_3", "position", [0, 0, 0.1]), ("shield_2", "position", [0, 0, 0.09]),
                 ("pillow_2", "position", [0, 0.06, 0]), ("stair_6", "size", [0, 0.1, 0]), ("canvas_2", "position", [-0.03, 0, 0]),
                 ("handle_4", "position", [0, 0.2, 0]), ("statue_2", "size", [0, 0.4, 0])]}
for level, faults in OWN.items():
    scene = json.load(open(f"{folder}/{level}.json"))
    by_id = {it["id"]: it for it in scene["entities"]}
    for name, field, by in faults:
        it = by_id[name]
        it[field] = [round(a + b, 3) for a, b in zip(it.get(field, [0, 0, 0]), by)]
    walker = by_id.get("walker_1") or by_id["visitor_1"]
    path = walker["values"]["path"]
    walker["values"]["path"] = path.replace("0 1 8;", "0 1 13;").replace("2.8 0.9 5;", "5.5 0.9 5;")
    json.dump(scene, open(f"{out}/own_{level}.json", "w"))
