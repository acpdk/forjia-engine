"""Writes the house of the trial: house.py OUT.json"""
import sys
from common import *

it = Level(5)
it.put("ground", (0, -0.35, 0), (40, 0.5, 34), (0.2, 0.26, 0.12))
it.put("floor", (0, -0.05, 0), (24, 0.1, 16), (0.3, 0.2, 0.12))
WALL = (0.66, 0.6, 0.5)
H = 3


def wall(x1, z1, x2, z2, doors=()):
    """A wall along x or z, with holes of 1.1 x 2.2 metres around the places `doors`."""
    along_x = z1 == z2
    a, b = (x1, x2) if along_x else (z1, z2)
    ends = [a] + [v for d in doors for v in (d - 0.55, d + 0.55)] + [b]
    for low, high in zip(ends[::2], ends[1::2]):
        m, l = (low + high) / 2, high - low
        it.on("wall", m if along_x else x1, 0, z1 if along_x else m, (l, H, 0.2) if along_x else (0.2, H, l), color=WALL)
    for d in doors:
        size = (1.1, H - 2.2, 0.2) if along_x else (0.2, H - 2.2, 1.1)
        it.on("lintel", d if along_x else x1, 2.2, z1 if along_x else d, size, color=WALL)


# Outside walls and the ones between: three rooms at the north, a corridor, three at the south.
wall(-12, -8, 12, -8); wall(-12, 8, 12, 8)
wall(-12, -7.9, -12, 7.9, [0]); wall(12, -7.9, 12, 7.9)
wall(-11.9, -1.5, 11.9, -1.5, [-8, 0, 8]); wall(-11.9, 1.5, 11.9, 1.5, [-8, 0, 8])
for x in (-4, 4):
    wall(x, -7.9, x, -1.6); wall(x, 1.6, x, 7.9)
# Doors: the hinge is at the side of the hole. Two are open.
for z in (-1.5, 1.5):
    for x in (-8, 0, 8):
        s = 1 if z > 0 else -1
        it.on("door", x - 0.5, 0.02, z + s * 0.63, (0.06, 2.15, 1.04), color=WOOD)
        it.put("handle", (x - 0.44, 1.05, z + s * 1.05), (0.06, 0.04, 0.12), IRON)
it.on("door", -12, 0.02, 0, (0.06, 2.15, 1.08), color=DARK)
# The corridor.
it.on("carpet", 0, 0, 0, (20, 0.02, 1.2), color=CLOTH)
for n in range(6):
    x = -10 + n * 4
    it.put("torch", (x, 1.9, -1.34), (0.08, 0.4, 0.12), DARK)
    it.put("flame", (x, 2.15, -1.34), (0.12, 0.12, 0.12), (1, 0.7, 0.3), shape="ball")
    it.put("light", (x, 2.15, -1.34), (0.14, 0.14, 0.14), lamp={"color": [2.2, 1.3, 0.5], "reach": 7})


def chair(x, z, yaw):
    """The back is at -z before it turns."""
    import math
    a = math.radians(yaw)
    turn = lambda dx, dz: (x + dx * math.cos(a) + dz * math.sin(a), z - dx * math.sin(a) + dz * math.cos(a))
    for dx in (-0.19, 0.19):
        for dz in (-0.19, 0.19):
            px, pz = turn(dx, dz)
            it.on("chair_leg", px, 0, pz, (0.05, 0.44, 0.05), color=DARK, yaw=yaw)
    it.on("chair_seat", x, 0.44, z, (0.46, 0.05, 0.46), color=WOOD, yaw=yaw)
    px, pz = turn(0, -0.205)
    it.on("chair_back", px, 0.49, pz, (0.46, 0.55, 0.05), color=WOOD, yaw=yaw)


def table(x, z, w, d, y=0.75):
    for dx in (-1, 1):
        for dz in (-1, 1):
            it.on("table_leg", x + dx * (w / 2 - 0.08), 0, z + dz * (d / 2 - 0.08), (0.08, y - 0.06, 0.08), color=DARK)
    it.on("table_top", x, y - 0.06, z, (w, 0.06, d), color=WOOD)


def shelf(x, z, s, books):
    """Against a wall along x; s is the way that it looks."""
    for dx in (-0.78, 0.78):
        it.on("shelf_side", x + dx, 0, z, (0.04, 2, 0.32), color=DARK)
    for k in range(5):
        it.on("shelf_board", x, 0.1 + k * 0.45, z, (1.52, 0.04, 0.3), color=WOOD)
        if k == 4:
            break
        for n in range(books):
            h = it.dice.uniform(0.24, 0.34)
            color = it.dice.choice([(0.35, 0.06, 0.05), (0.07, 0.16, 0.3), (0.1, 0.24, 0.1), (0.36, 0.25, 0.1)])
            it.on("book", x - 0.66 + n * 0.11 + it.dice.uniform(-0.01, 0.01), 0.14 + k * 0.45, z - s * 0.02, (0.07, h, 0.2), color=color)


def hanging_lamp(x, z):
    it.put("cord", (x, 2.72, z), (0.02, 0.56, 0.02), IRON)
    it.put("shade", (x, 2.34, z), (0.4, 0.2, 0.4), GOLD)
    it.put("light", (x, 2.34, z), (0.44, 0.24, 0.44), lamp={"color": [5, 4, 2.6], "reach": 8})


# Beams across the rooms, from which the lamps hang.
for x in (-8, 0, 8):
    for z in (-4.75, 4.75):
        it.on("roof_beam", x, H, z, (8, 0.2, 0.25), color=DARK)
        hanging_lamp(x, z)
# The dining room (north west).
table(-8, -4.75, 3, 1.2)
for dx in (-0.95, 0, 0.95):
    chair(-8 + dx, -5.65, 0); chair(-8 + dx, -3.85, 180)
    for dz in (-0.35, 0.35):
        it.on("plate", -8 + dx, 0.75, -4.75 + dz, (0.26, 0.02, 0.26), color=(0.8, 0.8, 0.76))
        it.on("cup", -8 + dx + 0.2, 0.75, -4.75 + dz * 0.6, (0.07, 0.1, 0.07), color=IRON)
model(it, "bust", "bust", -11.3, 0.9, -7.4, 0.5, yaw=45)
it.on("pedestal", -11.3, 0, -7.4, (0.4, 0.9, 0.4), color=PALE)
# The library (north).
shelf(-2.6, -7.7, 1, 13); shelf(0, -7.7, 1, 13); shelf(2.6, -7.7, 1, 13)
table(0, -4.2, 1.6, 0.8)
chair(0, -5, 0)
it.on("book", 0.3, 0.75, -4.2, (0.2, 0.04, 0.28), color=(0.35, 0.06, 0.05), yaw=25)
it.on("book", 0.31, 0.79, -4.2, (0.19, 0.04, 0.26), color=(0.07, 0.16, 0.3), yaw=12)
it.on("candle", -0.5, 0.75, -4.1, (0.05, 0.18, 0.05), color=(0.85, 0.8, 0.66))
# The armoury (north east).
for n in range(5):
    x = 5.4 + n * 1.3
    it.put("spear", (x, 1.18, -7.6), (0.05, 2.35, 0.05), WOOD, pitch=-10)
    it.put("shield", (x + 0.65, 1.7, -7.87), (0.62, 0.62, 0.06), CLOTH)
for n, x in enumerate((10.7, 9.6, 8.5)):
    model(it, "chest", "chest", x, 0, -2.1, 0.6, yaw=180)
it.on("barrel", 5, 0, -2.4, (0.6, 0.9, 0.6), color=WOOD); it.on("barrel", 5.7, 0, -2.4, (0.6, 0.9, 0.6), color=WOOD)
it.on("barrel", 5, 0, -3.1, (0.6, 0.9, 0.6), color=WOOD); it.on("barrel", 5.35, 0.9, -2.45, (0.6, 0.9, 0.6), color=WOOD)
# The bedroom (south west).
for x in (-10.4, -7, -5.2):
    it.on("bed_frame", x, 0, 6.8, (1.1, 0.35, 2.1), color=WOOD)
    it.on("mattress", x, 0.35, 6.8, (1, 0.18, 2), color=(0.75, 0.72, 0.64))
    it.on("blanket", x, 0.53, 6.45, (1.02, 0.04, 1.3), color=(0.1, 0.2, 0.42))
    it.on("pillow", x, 0.53, 7.5, (0.7, 0.12, 0.4), color=(0.85, 0.84, 0.8))
model(it, "chest", "chest", -8.7, 0, 7.3, 0.5, yaw=180)
# The gallery (south): statues in two rows that look at each other.
for x in (-3, 0, 3):
    it.on("plinth", x, 0, 6.9, (1.2, 0.5, 1.2), color=STONE)
    model(it, "statue", "statue", x, 0.5, 6.9, 1.2, yaw=180)
for n in range(4):
    it.put("painting", (-3.86, 1.7, 2.6 + n * 1.35), (0.06, 0.8, 1), GOLD)
    it.put("canvas", (-3.82, 1.7, 2.6 + n * 1.35), (0.02, 0.68, 0.88), [(0.1, 0.25, 0.4), (0.3, 0.12, 0.1), (0.12, 0.3, 0.14), (0.4, 0.3, 0.1)][n])
# The stair to the attic (south east).
for n in range(12):
    it.on("stair", 11.3 - n * 0.3, 0, 7.2, (0.3, 0.22 * (n + 1), 1.4), color=STONE)
it.on("landing", 6.4, 2.44, 7.2, (2.9, 0.2, 1.4), color=WOOD)
for x in (5.2, 7.7):
    it.on("pillar", x, 0, 6.6, (0.2, 2.44, 0.2), color=WOOD)
for n in range(9):
    it.put("key", (4.8 + n * 0.8, 1, 3), (0.1, 0.3, 0.04), GOLD, tags=["coin"])
# People and a lift. `path` is where they go.
person(it, "guard", 0, 0, 0, "walk", values={"path": "-11 0.92 0; 11 0.92 0", "speed": 1.2, "turns": True})
person(it, "cook", 0, 0, 0, "walk", values={"path": "-8 0.9 0; -8 0.9 -2.9; -10.6 0.9 -2.9; -10.6 0.9 -6.6; -10.6 0.9 -2.9; -8 0.9 -2.9", "speed": 1.1, "turns": True})
person(it, "visitor", 0, 0, 0, "walk", values={"path": "0 0.9 0; 0 0.9 5; 2.8 0.9 5; 2.8 0.9 3; 0 0.9 3", "speed": 1, "turns": True})
person(it, "reader", 1.6, 0, -6.6, "idle", yaw=180)
it.on("lift", 0, 0, 0, (1.3, 0.15, 1.3), color=IRON, values={"path": "4.8 0.075 5.2; 4.8 2.565 5.2", "speed": 0.8})
it.write(sys.argv[1], {"position": [0, 17, 15], "target": [0, 0, 0.5], "projection": {"kind": "perspective", "fov_degrees": 52}},
         MODELS, {"sun": {"direction": [0.3, 0.9, 0.35], "color": [1.6, 1.5, 1.35], "ambient": [0.45, 0.47, 0.55]},
                  "look": {"exposure": 0.95}})
