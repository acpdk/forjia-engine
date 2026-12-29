"""A temple with a garden, the last level that was not used to make the alarm: temple.py FILE. It needs `glb` beside it."""
import math, sys

from common import CLOTH, DARK, GOLD, IRON, MODELS, PALE, STONE, WOOD, Level, model

level = Level(909)
dice = level.dice
on, put = level.on, level.put

on("lawn", 0, -0.4, 0, (50, 0.4, 50), color=(0.2, 0.4, 0.15))
for n in range(4):
    on("terrace", 0, n * 0.25, 0, (22 - n, 0.25, 16 - n), color=PALE)
for n in range(16):
    turn = n * 22.5
    x, z = 5 * math.sin(math.radians(turn)), 5 * math.cos(math.radians(turn))
    on("foot", x, 1, z, (0.8, 0.2, 0.8), color=STONE, yaw=turn)
    on("shaft", x, 1.2, z, (0.5, 3.4, 0.5), color=PALE, yaw=turn)
    on("head", x, 4.6, z, (0.8, 0.25, 0.8), color=STONE, yaw=turn)
    if n % 4 == 1:
        put("banner", (x * 0.94, 3.2, z * 0.94), (0.4, 1.5, 0.03), color=CLOTH, yaw=turn)
    if n % 4 == 3:
        put("sconce", (x * 0.93, 2.6, z * 0.93), (0.1, 0.35, 0.12), color=IRON, yaw=turn)
        put("ember", (x * 0.93, 2.83, z * 0.93), (0.12, 0.12, 0.12), color=GOLD, shape="ball", yaw=turn)
        put("shine", (x * 0.93, 2.83, z * 0.93), (0.14, 0.14, 0.14), lamp={"color": [3, 2, 1], "reach": 6})
on("dome", 0, 4.85, 0, (11.4, 0.3, 11.4), color=GOLD)
on("altar", 0, 1, 0, (1.6, 0.9, 0.8), color=STONE)
for n in range(5):
    on("candle", -0.6 + n * 0.3, 1.9, 0, (0.06, 0.25, 0.06), color=PALE)
for side in (-1, 1):
    for n in range(12):
        on("slab", side * 0.55, 0, 9 + n * 1.1, (1, 0.05, 1), color=STONE)
    for n in range(6):
        on("urn_base", side * 2, 0, 9.5 + n * 2.2, (0.6, 0.5, 0.6), color=STONE)
        model(level, "urn_fern", "fern", side * 2, 0.5, 9.5 + n * 2.2, 0.35, yaw=dice.uniform(0, 360))
    for n in range(14):
        on("hedge", side * 12, 0, -14 + n * 2, (0.8, 1.1, 2), color=(0.1, 0.3, 0.1))
    for n in range(3):
        on("block", side * 7, 0, 10 + n * 3, (0.9, 0.7, 0.9), color=PALE)
        model(level, "figure", "statue", side * 7, 0.7, 10 + n * 3, 1.5, yaw=-90 * side)
for n in range(4):
    for dx in (-0.5, 0.5):
        on("bench_foot", -8 + n * 5 + dx, 0, -10, (0.12, 0.4, 0.4), color=STONE)
    on("bench_top", -8 + n * 5, 0.4, -10, (1.5, 0.08, 0.5), color=WOOD)
for n in range(25):
    turn, far = dice.uniform(0, 360), dice.uniform(15, 23)
    model(level, "bush", "shrub", far * math.sin(math.radians(turn)), 0, far * math.cos(math.radians(turn)),
          dice.uniform(0.5, 1.1), yaw=dice.uniform(0, 360))
for n in range(9):
    on("jar", 7.6 + (n % 3) * 0.45, 1, -3 + (n // 3) * 0.45, (0.36, 0.5, 0.36), color=dice.choice([CLOTH, DARK, WOOD]))
level.write(sys.argv[1],
            {"position": [0, 7, 26], "target": [0, 1, 0], "projection": {"kind": "perspective", "fov_degrees": 60}},
            {it: MODELS[it] for it in ("shrub", "fern", "statue")}, {})
