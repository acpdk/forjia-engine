"""Writes the market of the trial: market.py OUT.json"""
import math, sys
from common import *

it = Level(3)
it.put("ground", (0, -0.25, 0), (70, 0.5, 70), (0.2, 0.26, 0.12))
it.put("plaza", (0, 0.05, 0), (40, 0.1, 32), (0.42, 0.4, 0.36))
P = 0.1
# Two arcades to the north and the south.
for side in (-1, 1):
    z = side * 13
    for n in range(10):
        x = -15.75 + n * 3.5
        it.on("base", x, P, z, (0.9, 0.3, 0.9), color=STONE)
        it.on("column", x, P + 0.3, z, (0.5, 3.2, 0.5), color=PALE)
        it.on("capital", x, P + 3.5, z, (0.8, 0.25, 0.8), color=STONE)
    it.on("beam", 0, P + 3.75, z, (32.6, 0.4, 0.7), color=PALE)
# The fountain.
for x, z, w, d in [(-2.5, 0, 0.4, 5.4), (2.5, 0, 0.4, 5.4), (0, -2.5, 4.6, 0.4), (0, 2.5, 4.6, 0.4)]:
    it.on("rim", x, P, z, (w, 0.7, d), color=STONE)
it.on("water", 0, P, 0, (4.6, 0.5, 4.6), color=(0.03, 0.12, 0.13), water={"waves": 0.005})
it.on("plinth", 0, P, 0, (1.4, 1.2, 1.4), color=STONE)
model(it, "statue", "statue", 0, P + 1.2, 0, 2, yaw=0)
# Four corner statues that look at the middle.
for x, z in [(-9, -7), (9, -7), (9, 7), (-9, 7)]:
    it.on("plinth", x, P, z, (1.5, 0.9, 1.5), color=STONE, yaw=0)
    model(it, "statue", "statue", x, P + 0.9, z, 1.5, yaw=round(math.degrees(math.atan2(-x, -z)), 1))
# Stalls.
GOODS = [(0.75, 0.3, 0.1), (0.2, 0.45, 0.12), (0.7, 0.12, 0.08), (0.8, 0.68, 0.2)]
for n, (x, z) in enumerate([(-15, -8.5), (-15, 0), (-15, 8.5), (15, -8.5), (15, 0), (15, 8.5)]):
    for dx in (-1, 1):
        for dz in (-1.6, 1.6):
            it.on("post", x + dx, P, z + dz, (0.12, 2.4, 0.12), color=WOOD)
    it.on("roof", x, P + 2.4, z, (2.6, 0.1, 3.8), color=CLOTH if n % 2 else (0.1, 0.2, 0.42))
    it.on("trestle", x, P, z - 1.1, (0.7, 0.8, 0.1), color=DARK)
    it.on("trestle", x, P, z + 1.1, (0.7, 0.8, 0.1), color=DARK)
    it.on("counter", x, P + 0.8, z, (0.9, 0.08, 2.8), color=WOOD)
    for k in range(4):
        it.on("box", x, P + 0.88, z - 1.05 + k * 0.7, (0.5, 0.18, 0.5), color=DARK)
        for a in (-0.13, 0.13):
            for b in (-0.13, 0.13):
                it.on("fruit", x + a, P + 1.06, z - 1.05 + k * 0.7 + b, (0.2, 0.2, 0.2), color=GOODS[(n + k) % 4], shape="ball")
    s = 1 if x > 0 else -1
    it.on("crate", x + s * 1.9, P, z - 0.7, (0.7, 0.7, 0.7), color=WOOD, yaw=it.dice.randrange(-8, 8))
    it.on("crate", x + s * 1.9, P, z + 0.3, (0.7, 0.7, 0.7), color=WOOD, yaw=it.dice.randrange(-8, 8))
    it.on("crate", x + s * 1.9, P + 0.7, z - 0.25, (0.6, 0.6, 0.6), color=WOOD, yaw=it.dice.randrange(-20, 20))
# Lamp posts with a lantern that hangs from the arm.
for x in (-10.5, -3.5, 3.5, 10.5):
    for z in (-10.5, 10.5):
        s = 1 if z < 0 else -1
        it.on("lamp_foot", x, P, z, (0.35, 0.2, 0.35), color=IRON)
        it.on("lamp_post", x, P + 0.2, z, (0.1, 3, 0.1), color=IRON)
        it.put("lamp_arm", (x, P + 3.15, z + s * 0.4), (0.06, 0.06, 0.7), IRON)
        it.put("chain", (x, P + 2.97, z + s * 0.7), (0.03, 0.3, 0.03), IRON)
        it.put("lantern", (x, P + 2.67, z + s * 0.7), (0.24, 0.3, 0.24), (0.9, 0.7, 0.3))
        it.put("light", (x, P + 2.67, z + s * 0.7), (0.3, 0.36, 0.3), lamp={"color": [2.4, 1.5, 0.6], "reach": 7})
# Benches around the fountain that look at it.
for angle in range(0, 360, 45):
    a = math.radians(angle + 22.5)
    x, z, yaw = 5.6 * math.sin(a), 5.6 * math.cos(a), angle + 22.5
    along = (math.cos(a), -math.sin(a))
    for d in (-0.7, 0.7):
        it.on("bench_leg", x + along[0] * d, P, z + along[1] * d, (0.1, 0.42, 0.4), color=IRON, yaw=yaw)
    it.on("bench_seat", x, P + 0.42, z, (1.8, 0.07, 0.45), color=WOOD, yaw=yaw)
    it.on("bench_back", x + 0.2 * math.sin(a), P + 0.49, z + 0.2 * math.cos(a), (1.8, 0.45, 0.06), color=WOOD, yaw=yaw)
# Busts on small columns along the north arcade.
for n in range(6):
    x = -14 + n * 5.6
    it.on("pedestal", x, P, -14.8, (0.45, 1.1, 0.45), color=PALE)
    model(it, "bust", "bust", x, P + 1.1, -14.8, 0.6)
# Treasure, fires, coins.
for x, z, yaw in [(-6.5, 12.2, 180), (6.5, 12.2, 180), (0, -12, 0)]:
    model(it, "chest", "chest", x, P, z, 0.7, yaw=yaw)
for x, z in [(-12, -4.2), (12, 4.2)]:
    model(it, "fire_pit", "fire_pit", x, P, z, 0.36)
    it.on("fire", x, P + 0.2, z, (0.5, 0.1, 0.5), emitter={"effect": "fire"}, lamp={"color": [6, 2.6, 0.8], "reach": 8})
for n in range(12):
    it.put("coin", (-11 + n * 2, P + 0.9, 8.8), (0.4, 0.4, 0.08), GOLD, tags=["coin"])
# A stair to a platform at the west end, with a leaning ladder on its other side.
for n in range(6):
    it.on("step", 19.3 - n * 0.3, P, -13.5, (0.3, 0.2 * (n + 1), 1.6), color=STONE)
it.on("platform", 16.35, P, -13.5, (2.6, 1.4, 2.4), color=STONE)
it.put("ladder", (16.4, 0.9, -11.86), (0.5, 1.95, 0.08), WOOD, pitch=-20)
# The fence of the garden, and what grows in it.
for side in (-1, 1):
    for n in range(17):
        it.on("fence_post", -20 + n * 2.5, 0, side * 22, (0.14, 1.1, 0.14), color=WOOD)
    for n in range(16):
        for y in (0.45, 0.85):
            it.put("rail", (-18.75 + n * 2.5, y, side * 22), (2.5, 0.1, 0.06), WOOD)
for n in range(26):
    side = it.dice.choice((-1, 1))
    x, z = it.dice.uniform(-19, 19), side * it.dice.uniform(17, 21)
    kind = it.dice.choice(("fern", "shrub"))
    model(it, kind, kind, x, -0.02, z, it.dice.uniform(0.5, 1.0), yaw=it.dice.randrange(360))
for n in range(12):
    s = it.dice.uniform(0.4, 1.1)
    x, z = it.dice.uniform(-28, 28), it.dice.choice((-1, 1)) * it.dice.uniform(24, 31)
    it.put("rock", (x, s * 0.15, z), (s, s, s), (0.33, 0.32, 0.3), yaw=it.dice.randrange(360), shape="ball")
# People. `path` is where they walk.
person(it, "seller", -16.2, P, 0, "idle", yaw=90)
person(it, "seller", 16.2, P, 0, "idle", yaw=-90)
person(it, "guard", 0, P, 0, "walk", values={"path": "-12 1 -9.6; 12 1 -9.6; 12 1 -11; -12 1 -11", "speed": 1.3, "turns": True})
person(it, "walker", 0, P, 0, "walk", values={"path": "7.2 1 -4; 7.2 1 4; 0 1 8; -7.2 1 4; -7.2 1 -4; 0 1 -8", "speed": 1.3, "turns": True})
person(it, "walker", 0, P, 0, "walk", values={"path": "-12.5 1 -8; -12.5 1 -6; -10.6 1 -4; -10.6 1 6; -12.5 1 8; -10.6 1 6; -10.6 1 -4; -12.5 1 -6", "speed": 1.2, "turns": True})
it.on("cart", 0, 0, 0, (1.2, 0.6, 2), color=DARK, values={"path": "-22 0.3 14; -22 0.3 -14", "speed": 1.5, "turns": True})
fire = {"fire": {"count": 60, "life": 0.8, "spread": 8, "speed": [0.8, 1.6], "size": [0.4, 0.1], "ragged": 1, "stretch": 2,
                 "color": [[3, 1.5, 0.4], [2, 0.4, 0.06]], "opacity": [0.7, 0.3]}}
it.write(sys.argv[1], {"position": [-3, 6, 11.5], "target": [0.5, 0.2, -2], "projection": {"kind": "perspective", "fov_degrees": 62}},
         MODELS, {"sun": {"direction": [0.45, 0.7, 0.5], "color": [2.2, 2.0, 1.7], "ambient": [0.4, 0.45, 0.55]},
                  "sky": {"top": [0.16, 0.36, 0.85], "horizon": [0.62, 0.74, 0.9], "ground": [0.3, 0.27, 0.23]},
                  "look": {"exposure": 0.9, "glow": 0.03}, "effects": fire})
