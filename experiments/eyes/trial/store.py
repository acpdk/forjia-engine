"""A warehouse that was not used to make the alarm either: store.py FILE. It needs the folder `glb` beside the file."""
import sys

from common import CLOTH, DARK, GOLD, IRON, MODELS, PALE, STONE, WOOD, Level, model, person

level = Level(501)
dice = level.dice
on, put = level.on, level.put

on("slab", 0, -0.3, 0, (44, 0.3, 30), color=PALE)
for z in (-15, 15):
    on("long_wall", 0, 0, z, (44, 6, 0.3), color=STONE)
for n in range(12):
    on("truss", -20 + n * 3.6, 5.6, 0, (0.25, 0.4, 29.7), color=IRON)
    if n % 2:
        for z in (-7, 0, 7):
            put("wire", (-20 + n * 3.6, 5.2, z), (0.02, 0.8, 0.02), color=IRON)
            put("hood", (-20 + n * 3.6, 4.7, z), (0.6, 0.2, 0.6), color=CLOTH)
            put("glow", (-20 + n * 3.6, 4.56, z), (0.4, 0.08, 0.4), lamp={"color": [4, 3.6, 3], "reach": 8})
# Three rows of shelves with pallets and boxes of several sizes.
for row in range(3):
    z = -10 + row * 5
    for n in range(7):
        for dz in (-0.55, 0.55):
            on("upright", -18 + n * 3, 0, z + dz, (0.1, 4, 0.1), color=CLOTH)
    for n in range(6):
        for floor in range(3):
            y = 0.3 + floor * 1.3
            for dz in (-0.55, 0.55):
                put("beam", (-16.5 + n * 3, y, z + dz), (2.9, 0.12, 0.06), color=GOLD)
            on("tray", -16.5 + n * 3, y + 0.06, z, (2.8, 0.04, 1.2), color=IRON)
            if dice.random() < 0.7:
                wide = dice.uniform(0.5, 1.1)
                on("carton", -16.5 + n * 3 + dice.uniform(-0.6, 0.6), y + 0.1, z,
                   (wide, dice.uniform(0.3, 0.8), 0.8), color=WOOD, yaw=dice.uniform(-6, 6))
# A belt with rollers.
for n in range(30):
    put("roller", (4 + n * 0.45, 0.8, -8), (0.12, 0.12, 1), color=PALE)
for dz in (-0.55, 0.55):
    put("belt_side", (10.5, 0.8, -8 + dz), (13.6, 0.2, 0.1), color=IRON)
for n in range(5):
    for dz in (-0.55, 0.55):
        on("belt_leg", 4.5 + n * 3, 0, -8 + dz, (0.1, 0.7, 0.1), color=IRON)
for n in range(5):
    on("packet", 5 + n * 2.2, 0.86, -8, (0.5, 0.35, 0.5), color=WOOD)
# Desks.
for n in range(6):
    x, z = 8 + (n % 3) * 4, 6 + (n // 3) * 4
    for dx in (-0.8, 0.8):
        on("desk_side", x + dx, 0, z, (0.05, 0.72, 0.7), color=WOOD)
    on("desk", x, 0.72, z, (1.7, 0.04, 0.8), color=WOOD)
    on("screen_foot", x, 0.76, z + 0.2, (0.25, 0.1, 0.15), color=DARK)
    on("screen", x, 0.86, z + 0.2, (0.6, 0.36, 0.03), color=DARK)
    on("keyboard", x, 0.76, z - 0.15, (0.45, 0.03, 0.15), color=IRON)
    on("stool", x + dice.uniform(-0.15, 0.15), 0, z - 0.8, (0.4, 0.45, 0.4), color=CLOTH, yaw=dice.uniform(-30, 30))
    if n % 2:
        on("mug", x + 0.5, 0.76, z - 0.1, (0.08, 0.1, 0.08), color=GOLD)
for n in range(8):
    on("drum", -18 + (n % 4) * 0.75, (n // 4) * 0.9, 9, (0.6, 0.9, 0.6), color=CLOTH)
for n in range(3):
    model(level, "chest", "chest", -8 + n * 2, 0, 12, 0.6)
person(level, "clerk", 2, 0, 4, "walk", values={"path": "2 0.9 4; 2 0.9 -4", "speed": 1.2, "turns": True})
level.write(sys.argv[1],
            {"position": [18, 5, 13], "target": [0, 1, 0], "projection": {"kind": "perspective", "fov_degrees": 60}},
            {it: MODELS[it] for it in ("chest", "person")}, {})
