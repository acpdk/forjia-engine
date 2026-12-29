"""A train station that was not used to make the alarm: station.py FILE. It needs the folder `glb` beside the file."""
import sys

from common import CLOTH, DARK, GOLD, IRON, MODELS, PALE, STONE, WOOD, Level, model

level = Level(77)
dice = level.dice
on, put = level.on, level.put

on("ground", 0, -0.5, 0, (60, 0.5, 40), color=(0.3, 0.32, 0.28))
for side in (-1, 1):
    z = side * 9
    on("platform", 0, 0, z, (50, 0.8, 7), color=STONE)
    on("edge", 0, 0.8, z - side * 3.4, (50, 0.02, 0.2), color=GOLD)
    for n in range(9):
        x = -20 + n * 5
        on("pillar", x, 0.8, z, (0.3, 3.6, 0.3), color=IRON)
        put("bracket", (x, 4.2, z - side * 0.55), (0.12, 0.12, 0.8), color=IRON)
        if n % 2:
            put("clock", (x, 2.9, z - side * 0.2), (0.4, 0.4, 0.1), color=PALE)
    on("canopy", 0, 4.4, z, (44, 0.15, 5), color=(0.25, 0.4, 0.35))
    for n in range(8):
        x = -17.5 + n * 5
        on("seat_leg", x - 0.8, 0.8, z + side * 1.5, (0.08, 0.42, 0.45), color=IRON)
        on("seat_leg", x + 0.8, 0.8, z + side * 1.5, (0.08, 0.42, 0.45), color=IRON)
        on("seat", x, 1.22, z + side * 1.5, (1.9, 0.06, 0.5), color=WOOD)
        put("seat_back", (x, 1.55, z + side * 1.72), (1.9, 0.4, 0.05), color=WOOD)
        if n % 3 == 0:
            on("bin", x + 1.6, 0.8, z + side * 1.5, (0.4, 0.7, 0.4), color=CLOTH)
        if n % 3 == 1:
            on("suitcase", x + dice.uniform(-0.4, 0.4), 1.28, z + side * 1.45, (0.5, 0.35, 0.2), color=DARK,
               yaw=dice.uniform(-15, 15))
    for n in range(4):
        put("lamp_rod", (-15 + n * 10, 4.15, z + side * 0.8), (0.03, 0.5, 0.03), color=IRON)
        put("globe", (-15 + n * 10, 3.75, z + side * 0.8), (0.3, 0.3, 0.3), color=(1, 0.95, 0.8), shape="ball")
        put("light", (-15 + n * 10, 3.75, z + side * 0.8), (0.32, 0.32, 0.32), lamp={"color": [4, 3.4, 2.4], "reach": 9})
for track in (-2.2, 2.2):
    for n in range(48):
        on("sleeper", -28.2 + n * 1.2, 0, track, (0.25, 0.12, 2.4), color=DARK)
    for side in (-0.72, 0.72):
        for n in range(7):
            on("rail", -24 + n * 8, 0.12, track + side, (8, 0.14, 0.08), color=IRON)
for n in range(5):
    on("stair", 25.2 + n * 0.32, 0, 9, (0.32, 0.8 - n * 0.16, 3), color=STONE)
x, z = -22, 10.5
on("kiosk_floor", x, 0.8, z, (3, 0.05, 2.6), color=WOOD)
for dx in (-1.45, 1.45):
    on("kiosk_side", x + dx, 0.85, z, (0.1, 2.4, 2.6), color=CLOTH)
on("kiosk_top", x, 3.25, z, (3.2, 0.1, 2.8), color=CLOTH)
for row in range(4):
    put("rack", (x, 1.2 + row * 0.5, z + 1.1), (2.8, 0.04, 0.35), color=PALE)
    for n in range(14):
        on("bottle", x - 1.3 + n * 0.2, 1.22 + row * 0.5, z + 1.1, (0.08, 0.26, 0.08),
           color=dice.choice([(0.1, 0.5, 0.2), (0.6, 0.3, 0.1), (0.2, 0.3, 0.6)]))
for n in range(6):
    model(level, "bush", "shrub", -24 + n * 9.6 + dice.uniform(-0.5, 0.5), 0, 15 + dice.uniform(0, 1), dice.uniform(0.8, 1.2),
          yaw=dice.uniform(0, 360))
for n in range(12):
    on("parcel", 14 + (n % 4) * 0.7, 0.8 + (n // 4) * 0.5, -11, (0.6, 0.5, 0.5), color=WOOD)
for x in (-23, 23):
    on("plinth", x, 0.8, -9, (0.9, 0.8, 0.9), color=PALE)
    model(level, "bust", "bust", x, 1.6, -9, 0.7)
level.write(sys.argv[1],
            {"position": [0, 6, 24], "target": [0, 1, 0], "projection": {"kind": "perspective", "fov_degrees": 60}},
            {it: MODELS[it] for it in ("shrub", "bust")}, {})
