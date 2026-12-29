"""Writes the village of the experiment, a scene for each seed: village.py MODELS_FOLDER OUT_FOLDER SEED...

A seed such as `c7` is seed 7 without the crowd and the explosions, so that only the place matters.

The models are CC0, of Poly Haven, and are not in the repository.
"""
import json, os, random, shutil, sys

models, out, seeds = sys.argv[1], sys.argv[2], sys.argv[3:]
os.makedirs(out, exist_ok=True)
if not os.path.exists(f"{out}/glb"):
    shutil.copytree(models, f"{out}/glb")
dice = random.Random(7)
E, used = [], set()


def put(kind, x, z, size, y=None, color=(1, 1, 1), yaw=0, **more):
    E.append({"id": f"{kind}_{len(E)}", "position": [x, size[1] / 2 if y is None else y, z], "size": list(size),
              "color": list(color), "rotation": [0, yaw, 0], **more})


def model(name, x, z, size, **more):
    used.add(name)
    put(name.lower(), x, z, size, model=name.lower(), yaw=dice.randrange(360), **more)


put("floor", 0, 0, (90, 0.2, 90), y=-0.1, color=(0.35, 0.33, 0.28))
MARKS = {"fires": (-25, -25), "lamps": (25, -25), "pond": (25, 25), "wood": (-25, 25), "plain": (0, 0)}
for name, (x, z) in MARKS.items():
    put("mark", x, z, (0.1, 0.1, 0.1), y=-1, tags=["mark"])
# Fires with thick smoke: pixels painted many times.
for _ in range(7):
    x, z = -25 + dice.uniform(-7, 7), -25 + dice.uniform(-7, 7)
    model("stone_fire_pit", x, z, (1.45, 0.4, 1.45))
    put("fire", x, z, (0.6, 0.1, 0.6), y=0.4, emitter={"effect": "fire"})
    put("smoke", x, z, (1, 0.2, 1), y=1.6, emitter={"effect": "smoke"})
# Lamps with shadows, and statues.
for _ in range(14):
    x, z = 25 + dice.uniform(-9, 9), -25 + dice.uniform(-9, 9)
    put("lamp", x, z, (0.2, 0.2, 0.2), y=2.6, lamp={"color": [4, 2.6, 1.3], "reach": 8, "shadows": True})
for _ in range(8):
    model(dice.choice(["gothic_statue", "treasure_chest", "marble_bust_01"]), 25 + dice.uniform(-9, 9),
          -25 + dice.uniform(-9, 9), (1.9, 2.2, 2.0))
put("pond", 25, 25, (18, 1.5, 18), y=-0.6, water={"waves": 0.3})
for _ in range(70):
    model(dice.choice(["fern_b", "shrub_a"]), -25 + dice.uniform(-10, 10), 25 + dice.uniform(-10, 10), (1.6, 1.2, 1.6))
# Walls that hide one place from another.
for x, z, w, d in [(-12, -30, 0.5, 22), (12, -30, 0.5, 22), (-12, 30, 0.5, 20), (12, 32, 0.5, 18),
                   (-32, 0, 16, 0.5), (32, 0, 16, 0.5), (-14, 4, 8, 0.5), (14, -5, 8, 0.5)]:
    put("wall", x, z, (w, 5, d), color=(0.5, 0.42, 0.36))
used.add("persona")
for i in range(8):
    put("person", dice.uniform(-20, 20), dice.uniform(-20, 20), (0.6, 1.83, 0.6), model="persona", tags=["crowd"],
        animation={"name": "walk", "offset": 0.13 * i})
for _ in range(3):
    put("blast", 0, 0, (1, 1, 1), y=-20, tags=["blast"])
effect = {"spread": 12, "opacity": [0.3, 0]}
scene = {
    "format": 1, "background": [0.42, 0.6, 0.85],
    "camera": {"position": [0, 1.7, 0], "target": [0, 1.7, 1], "projection": {"kind": "perspective", "fov_degrees": 60}},
    "sun": {"direction": [0.55, 0.75, 0.5], "color": [3, 2.7, 2.2], "ambient": [0.45, 0.55, 0.7], "shadows": False},
    "sky": {"top": [0.16, 0.36, 0.85], "horizon": [0.62, 0.74, 0.9], "ground": [0.3, 0.27, 0.23]},
    "fog": {"visibility": 300}, "look": {"exposure": 0.9, "glow": 0.05},
    "models": {name.lower(): f"glb/{name}.glb" for name in sorted(used)},
    "effects": {
        "fire": {**effect, "count": 120, "life": 0.8, "speed": [1, 2], "size": [0.55, 0.08], "adds_light": True,
                 "color": [[4, 1.3, 0.25], [2, 0.15, 0.02]]},
        "smoke": {**effect, "count": 50, "life": 4, "speed": [0.7, 1.2], "size": [0.8, 3], "opacity": [0.25, 0],
                  "color": [[0.2, 0.2, 0.2], [0.3, 0.3, 0.3]], "lit": True},
        "blast": {**effect, "count": 150, "life": 1.5, "once": True, "spread": 180, "speed": [1, 4],
                  "size": [0.8, 3], "color": [[3, 1.5, 0.5], [0.2, 0.2, 0.2]]}},
    "entities": E}
for seed in seeds:
    with open(f"{out}/{seed}.json", "w") as file:
        calm = seed.startswith("c")
        entities = [it for it in E if not (calm and {"crowd", "blast"} & set(it.get("tags", [])))]
        json.dump({**scene, "entities": entities, "seed": int(seed.lstrip("c"))}, file)
