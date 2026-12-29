"""Writes the village on a hill, where the level file does not tell the shape of things: hill.py FOLDER"""
import json, math, os, random, sys
import numpy as np
from shapes import Mesh, turn

out = sys.argv[1]
os.makedirs(f"{out}/glb", exist_ok=True)
dice = random.Random(11)
WOOD, DARK, PALE = (0.33, 0.2, 0.1), (0.16, 0.1, 0.06), (0.5, 0.36, 0.2)
STONE, GREY, WALL = (0.36, 0.35, 0.33), (0.25, 0.25, 0.26), (0.66, 0.6, 0.48)
ROOF, IRON, LEAF, PINE = (0.38, 0.12, 0.07), (0.06, 0.06, 0.07), (0.14, 0.27, 0.07), (0.06, 0.18, 0.09)
M = {}


def new(name):
    M[name] = Mesh()
    return M[name]


# The land: hills, flat where there are houses and the street, and a shore at the east.
PADS = [(-22, 9, 6), (-10, 9.5, 6), (3, 9, 6), (-17, -10, 6), (-3, -10.5, 6), (10, -10, 6)]


def smooth(v):
    v = min(max(v, 0), 1)
    return v * v * (3 - 2 * v)


def raw(x, z):
    y = 2.6 + 1.7 * math.sin(x * 0.11 + 1) * math.cos(z * 0.13) + 0.9 * math.sin(z * 0.21 + x * 0.05) + abs(z) * 0.09
    street = smooth((5.5 - abs(z)) / 3) if x > -32 else 0
    y += (2 - y) * street
    for px, pz, r in PADS:
        y += (2 + abs(pz) * 0.03 - y) * smooth((r + 2.5 - math.hypot(x - px, z - pz)) / 2.5)
    return y + (-2.2 - y) * smooth((x - 17) / 9)


SIDE = 40
GRID = {(x, z): raw(x, z) for x in range(-SIDE, SIDE + 1) for z in range(-SIDE, SIDE + 1)}


def ground(x, z):
    a, b = min(math.floor(x), SIDE - 1), min(math.floor(z), SIDE - 1)
    u, v = x - a, z - b
    p, q, r, s = GRID[a, b], GRID[a + 1, b], GRID[a, b + 1], GRID[a + 1, b + 1]
    return p + (q - p) * u + (s - q) * v if u >= v else p + (s - r) * u + (r - p) * v


land = []
for (a, b) in GRID:
    if a < SIDE and b < SIDE:
        P = lambda i, j: (a + i, GRID[a + i, b + j], b + j)
        land += [(P(0, 0), P(1, 1), P(1, 0)), (P(0, 0), P(0, 1), P(1, 1))]
new("land").add((0.19, 0.25, 0.1), land)
e = [(-SIDE, -SIDE), (SIDE, -SIDE), (SIDE, SIDE), (-SIDE, SIDE)]
skirt = []
for (x1, z1), (x2, z2) in zip(e, e[1:] + e[:1]):
    for k in range(2 * SIDE):
        f = lambda t: (x1 + (x2 - x1) * t / (2 * SIDE), z1 + (z2 - z1) * t / (2 * SIDE))
        (xa, za), (xb, zb) = f(k), f(k + 1)
        A, B, C, D = (xa, GRID[int(xa), int(za)], za), (xb, GRID[int(xb), int(zb)], zb), (xb, -5, zb), (xa, -5, za)
        skirt += [(A, B, C), (A, C, D)]
M["land"].add((0.19, 0.25, 0.1), skirt).add((0.19, 0.25, 0.1), [((-SIDE, -5, -SIDE), (SIDE, -5, -SIDE), (SIDE, -5, SIDE)), ((-SIDE, -5, -SIDE), (SIDE, -5, SIDE), (-SIDE, -5, SIDE))])

# A house is 6 x 5 metres with a door at +z, two windows with a sill, a gable roof and a chimney.
for name, color in (("house", WALL), ("cottage", (0.55, 0.42, 0.36))):
    h = new(name)
    h.box(STONE, (0, 0.05, 0), (6, 0.5, 5))
    top = 0.3
    for x, w in ((-2.7, 0.6), (-0.95, 0.9), (0.95, 0.9), (2.7, 0.6)):
        h.box(color, (x, top + 1.3, 2.4), (w, 2.6, 0.2))
    h.box(color, (0, top + 2.35, 2.4), (1, 0.5, 0.2))
    for x in (-1.9, 1.9):
        h.box(color, (x, top + 0.45, 2.4), (1, 0.9, 0.2)); h.box(color, (x, top + 2.25, 2.4), (1, 0.7, 0.2))
        h.box(WOOD, (x, top + 0.93, 2.5), (1.1, 0.06, 0.5))
    h.box(color, (0, top + 1.3, -2.4), (6, 2.6, 0.2))
    for x in (-2.9, 2.9):
        h.box(color, (x, top + 1.3, 0), (0.2, 2.6, 4.6))
    for s in (-1, 1):
        h.box(ROOF, (0, 3.72, s * 1.45), (6.8, 0.14, 3.45), tilt=s * 30)
    for x in (-2.9, 2.9):
        g = [(x, 2.9, -2.4), (x, 2.9, 2.4), (x, 4.2, 0)]
        h.add(color, [g, g[::-1]])
    h.box(STONE, (1.9, 4.2, -1), (0.6, 1.8, 0.6))
    h.box(STONE, (0, 0.0, 2.9), (1.4, 0.3, 0.8))
new("pine").lathe(DARK, (0, 0, 0), [(0.2, 0), (0.14, 1.4)], 8)
for y, r in ((1.0, 1.35), (2.1, 1.05), (3.2, 0.7)):
    M["pine"].lathe(PINE, (0, y, 0), [(r, 0), (0.02, 1.7)], 10)
new("oak").lathe(DARK, (0, 0, 0), [(0.34, 0), (0.22, 0.6), (0.18, 2.4)], 8, lean=(0.28, 0.05))
for p, r in (((0.9, 3.1, 0.2), 1.25), ((-0.1, 2.9, 0.6), 0.9), ((1.5, 2.6, -0.5), 0.85)):
    M["oak"].ball(LEAF, p, (r, r * 0.8, r), 0.12, dice)
for n in (1, 2, 3):
    new(f"rock_{'abc'[n - 1]}").ball(GREY, (0, 0.3, 0), (0.8 + 0.1 * n, 0.5, 0.6), 0.16, dice, 7, 9)
f = new("fence")
for z in (-1.1, 0, 1.1):
    f.box(WOOD, (0, 0.5, z), (0.12, 1.2, 0.12))
for y in (0.45, 0.85):
    f.box(PALE, (0.08, y, 0), (0.04, 0.12, 2.5))
new("barrel").lathe(WOOD, (0, 0, 0), [(0.25, 0), (0.33, 0.4), (0.25, 0.85)], 14)
new("crate").box(PALE, (0, 0.3, 0), (0.6, 0.6, 0.6)).box(WOOD, (0, 0.3, 0), (0.64, 0.08, 0.64))
new("sack").ball((0.45, 0.36, 0.22), (0, 0.26, 0), (0.28, 0.27, 0.24), 0.06, dice).ball((0.45, 0.36, 0.22), (0.03, 0.55, 0), (0.09, 0.08, 0.09))
b = new("bucket").lathe(WOOD, (0, 0, 0), [(0.13, 0), (0.18, 0.28)], 12)
for x in (-0.17, 0.17):
    b.box(IRON, (x, 0.36, 0), (0.02, 0.2, 0.02))
b.box(IRON, (0, 0.46, 0), (0.36, 0.02, 0.02))
c = new("cart").box(WOOD, (0, 0.72, 0), (1.2, 0.1, 2.2))
for x in (-0.57, 0.57):
    c.box(WOOD, (x, 0.92, 0), (0.06, 0.3, 2.2))
    c.box(DARK, (x * 0.8, 0.72, 1.8), (0.07, 0.07, 1.6))
for x in (-0.7, 0.7):
    wheel = Mesh().lathe(DARK, (0, 0, 0), [(0.5, -0.05), (0.5, 0.05)], 16).triangles()
    c.add(DARK, wheel[:, :, [1, 0, 2]][:, ::-1] + np.array((x, 0.5, -0.2)))
c.box(DARK, (0, 0.26, 1.7), (0.08, 0.86, 0.08))
t = new("table").box(PALE, (0, 0.72, 0), (1.7, 0.06, 0.8))
for x in (-0.75, 0.75):
    t.box(WOOD, (x, 0.345, 0), (0.08, 0.69, 0.6))
for s in (-1, 1):
    t.box(PALE, (0, 0.42, s * 0.75), (1.7, 0.05, 0.28))
    for x in (-0.7, 0.7):
        t.box(WOOD, (x, 0.2, s * 0.75), (0.06, 0.4, 0.22))
new("mug").lathe(STONE, (0, 0, 0), [(0.045, 0), (0.05, 0.12)], 10).box(STONE, (0.07, 0.06, 0), (0.04, 0.07, 0.015))
new("loaf").ball((0.5, 0.28, 0.1), (0, 0.06, 0), (0.17, 0.065, 0.09), 0.05, dice)
new("bowl").lathe(WOOD, (0, 0, 0), [(0.06, 0), (0.13, 0.08)], 12)
w = new("well")
for a in range(0, 360, 30):
    r = math.radians(a)
    w.box(STONE, (0.8 * math.sin(r), 0.4, 0.8 * math.cos(r)), (0.46, 0.9, 0.24), yaw=a)
w.lathe((0.02, 0.05, 0.07), (0, -0.05, 0), [(0.7, 0), (0.7, 0.25)], 12)
for x in (-0.8, 0.8):
    w.box(WOOD, (x, 1.45, 0), (0.1, 1.3, 0.1))
for s in (-1, 1):
    w.box(ROOF, (0, 2.25, s * 0.42), (2.2, 0.06, 1), tilt=s * 30)
w.box(DARK, (0, 1.8, 0), (1.8, 0.09, 0.09))
new("lamp_post").box(DARK, (0, 1.4, 0), (0.12, 3, 0.12)).box(DARK, (0, 2.75, 0.35), (0.07, 0.07, 0.8)).box(IRON, (0, 2.68, 0.7), (0.02, 0.1, 0.02))
l = new("lantern").box((0.95, 0.7, 0.3), (0, 0.16, 0), (0.16, 0.24, 0.16)).box(IRON, (0, 0.02, 0), (0.22, 0.04, 0.22)).box(IRON, (0, 0.3, 0), (0.22, 0.04, 0.22))
l.box(IRON, (0, 0.38, 0), (0.03, 0.12, 0.03))
s = new("sign").box(IRON, (0, 0.62, 0.35), (0.04, 0.04, 0.7)).box(PALE, (0, 0.3, 0.38), (0.05, 0.44, 0.56))
for z in (0.2, 0.56):
    s.box(IRON, (0, 0.56, z), (0.015, 0.1, 0.015))
new("pot").lathe((0.5, 0.2, 0.1), (0, 0, 0), [(0.08, 0), (0.12, 0.18)], 10).ball(LEAF, (0, 0.28, 0), (0.17, 0.14, 0.15), 0.15, dice)
l = new("ladder")
for x in (-0.22, 0.22):
    l.box(PALE, (x, 1.6, 0), (0.06, 3.2, 0.06))
for n in range(9):
    l.box(PALE, (0, 0.3 + n * 0.33, 0), (0.42, 0.04, 0.04))
d = new("pier").box(PALE, (0, 0.95, 0), (2.4, 0.1, 3))
for x in (-1, 1):
    for z in (-1.2, 1.2):
        d.lathe(DARK, (x, -3, z), [(0.1, 0), (0.1, 3.9)], 8)
h = new("boat")
ribs = [(-1.8, 0.35, 0.25), (-1, 0.62, 0.05), (0.2, 0.7, 0), (1.2, 0.5, 0.08), (2, 0.04, 0.45)]
for (z1, w1, y1), (z2, w2, y2) in zip(ribs, ribs[1:]):
    for s in (-1, 1):
        q = [(s * w1, 0.62, z1), (s * w2, 0.62 + (0.12 if z2 == 2 else 0), z2), (s * w2 * 0.5, y2, z2), (s * w1 * 0.5, y1, z1)]
        i = [tuple(np.array(p) + (-s * 0.05, 0.05, 0)) for p in q]
        for face, way in ((q, s), (i, -s)):
            k = [(face[0], face[2], face[1]), (face[0], face[3], face[2])]
            h.add(WOOD, [v if way < 0 else v[::-1] for v in k])
    q = [(-w1 * 0.5, y1, z1), (w1 * 0.5, y1, z1), (w2 * 0.5, y2, z2), (-w2 * 0.5, y2, z2)]
    up = [tuple(np.array(p) + (0, 0.05, 0)) for p in q]
    h.add(DARK, [(q[0], q[1], q[2]), (q[0], q[2], q[3]), (up[0], up[2], up[1]), (up[0], up[3], up[2])])
h.box(PALE, (0, 0.42, -0.7), (1.05, 0.05, 0.3)).box(PALE, (0, 0.42, 0.6), (1.05, 0.05, 0.3)).box(WOOD, (0, 0.42, -1.8), (0.6, 0.42, 0.05))
b = new("bridge")
for n in range(10):
    x = -2.25 + n * 0.5
    y = lambda x: 0.75 * (1 - (x / 2.5) ** 2)
    b.box(STONE, (x, y(x) - 0.15, 0), (0.52, 0.5, 2))
    for z in (-0.92, 0.92):
        b.box(GREY, (x, y(x) + 0.35, z), (0.52, 0.55, 0.16))
g = new("gull").ball((0.8, 0.8, 0.78), (0, 0.17, 0), (0.08, 0.08, 0.17)).ball((0.8, 0.8, 0.78), (0, 0.27, 0.13), (0.045, 0.045, 0.05)).box((0.7, 0.4, 0.05), (0, 0.26, 0.2), (0.02, 0.02, 0.07))
for x in (-0.03, 0.03):
    g.box((0.7, 0.4, 0.05), (x, 0.05, 0), (0.012, 0.1, 0.012))
new("log").lathe(DARK, (0, 0, 0), [(0.17, 0), (0.15, 1.6)], 9)
log = M["log"].triangles()[:, :, [2, 0, 1]]
M["log"] = Mesh().add(DARK, log + np.array((0, 0.17, 0)))

BOX = {}
for name, mesh in M.items():
    mesh.write(f"{out}/glb/{name}.glb")
    t = mesh.triangles().reshape(-1, 3)
    BOX[name] = (t.min(0), t.max(0), t)
FILES = {"person": "persona", "chest": "treasure_chest", "bust": "marble_bust_01", "statue": "gothic_statue", "fern": "fern_b", "shrub": "shrub_a", "fire_pit": "stone_fire_pit"}
EXTENT = {"bust": (0.2718, 0.5149, 0.2997), "chest": (0.959, 0.619, 0.5229), "fern": (0.9897, 0.4277, 0.8937),
          "fire_pit": (1.4485, 0.3883, 1.4332), "shrub": (0.2006, 0.4028, 0.1512), "statue": (1.4775, 1.7399, 1.5638)}
for name, size in EXTENT.items():
    half = np.array(size) / 2
    BOX[name] = (np.array((-half[0], 0, -half[2])), np.array((half[0], size[1], half[2])), None)
entities, count = [], {}


def raw_put(kind, place, size, **more):
    count[kind] = count.get(kind, 0) + 1
    it = {"id": f"{kind}_{count[kind]}", "position": [round(float(v), 3) for v in place], "size": [round(float(v), 4) for v in size], "color": [1, 1, 1], **more}
    entities.append(it)
    return it


def put(name, x, y, z, scale=1.0, yaw=0.0, pitch=0.0, **more):
    """Puts the origin of a model at a place. The level has the middle of its box instead."""
    low, high, _ = BOX[name]
    middle = turn(yaw, pitch) @ ((low + high) / 2 * scale) + np.array((x, y, z))
    angles = {"rotation": [round(pitch, 2), round(yaw, 2), 0]} if yaw or pitch else {}
    kind = more.pop("kind", name.rstrip("abc").rstrip("_") if name.startswith("rock") else name)
    raw_put(kind, middle, (high - low) * scale, model=name, **angles, **more)
    return lambda px, py, pz: turn(yaw, pitch) @ (np.array((px, py, pz)) * scale) + np.array((x, y, z))


def base_on_land(name, x, z, scale, yaw, reach):
    """The height at which the lowest part of a model leaves no gap on a slope."""
    _, _, points = BOX[name]
    if points is None:
        r = reach * scale
        return min(ground(x + r * math.sin(a), z + r * math.cos(a)) for a in np.linspace(0, 6.28, 9))
    low = points[points[:, 1] < points[:, 1].min() + 0.05]
    spots = low @ turn(yaw).T * scale
    return min(ground(x + p[0], z + p[2]) - p[1] for p in spots)


def on_land(name, x, z, scale=1.0, yaw=None, reach=0.2, sink=0.0, **more):
    yaw = dice.uniform(0, 360) if yaw is None else yaw
    y = base_on_land(name, x, z, scale, yaw, reach) - sink
    return put(name, x, y, z, scale, yaw, **more)


busy = []


def free(x, z, r):
    if any(math.hypot(x - a, z - b) < r + c for a, b, c in busy):
        return False
    busy.append((x, z, r))
    return True


def person(kind, x, y, z, animation, yaw=0, **more):
    raw_put(kind, (x, y + 0.9, z), (0.6, 1.8, 0.5), model="person", rotation=[0, yaw, 0], animation={"name": animation}, **more)


low, high, _ = BOX["land"]
raw_put("land", (low + high) / 2, high - low, model="land")
raw_put("sea", (27, -1.4, 0), (26, 2.8, 80), water={"waves": 0.02})
entities[-1]["color"] = [0.03, 0.12, 0.14]
# Houses with what is in and on them.
for n, (px, pz, r) in enumerate(PADS):
    busy.append((px, pz, 5.4))
    yaw = (180 if pz > 0 else 0) + dice.uniform(-14, 14)
    name = ("house", "cottage")[n % 2]
    k = dice.uniform(0.95, 1.1)
    y = ground(px, pz)
    at = put(name, px, y, pz, k, yaw, kind="house")
    for x in (-1.9, 1.9):
        spot = at(x + dice.uniform(-0.25, 0.25), 1.26, 2.6)
        put("pot", *spot, dice.uniform(0.85, 1.1), dice.uniform(0, 360))
    spot = at(-1.2, 0.3, -1.2)
    put("table", *spot, 0.95, yaw + dice.uniform(-6, 6))
    top = lambda x, z: turn(yaw) @ (np.array((x, 0, z))) + spot + np.array((0, 0.7125, 0))
    put("bowl", *top(-0.4, 0.1), 1, dice.uniform(0, 360)); put("mug", *top(0.2, -0.15), 1, dice.uniform(0, 360)); put("loaf", *(top(0.5, 0.12) + (0, 0.004, 0)), 1, dice.uniform(0, 360))
    h = 0.55
    chest = at(1.9, 0.3, -1.6)
    put("chest", *chest, h / 0.619, yaw + dice.uniform(-10, 10))
    if n % 2 == 0:
        put("sign", *at(1.05, 1.95, 2.5), 0.9, yaw)
    if n in (1, 3, 5):
        put("gull", *at(-2 + n * 0.5, 4.63, 0), 1, dice.uniform(0, 360))
    if n in (0, 2, 4):
        lean = -14
        foot = at(-3.95, 0, 0.8)
        # It leans on the side of the house.
        side = yaw + 90
        put("ladder", foot[0], ground(foot[0], foot[2]) - 0.01, foot[2], 0.9, side, 0)
        entities.pop(); count["ladder"] -= 1
        # Its top touches the wall, whose outside is 3 metres from the middle.
        near = 3 * k + 0.03 * 0.9 + 3.2 * 0.9 * math.sin(math.radians(14)) * 0.86
        foot = np.array((px, 0, pz)) + turn(yaw) @ np.array((-near, 0, 0.8))
        put("ladder", foot[0], ground(foot[0], foot[2]), foot[2], 0.9, side, 14)
    for x, z in ((3.5, 1.2), (3.55, 0.2)):
        spot = at(x, 0, z)
        on_land("barrel", spot[0], spot[2], dice.uniform(0.9, 1.05), reach=0.2)
    spot = at(-0.2, 0, -4.4)
    for n in range(3):
        q = turn(yaw) @ np.array((n * 0.36 - 0.36, 0, 0))
        put("log", spot[0] + q[0], max(ground(spot[0] + q[0], spot[2] + q[2] + d) for d in (-0.8, 0, 0.8)), spot[2] + q[2], 1, yaw + 0)
# The street: stalls of tables, lamp posts, the well, carts.
for x in (-27, -19, -11, -3, 5, 13):
    s = 1 if (x // 8) % 2 else -1
    z = s * 3.1
    busy.append((x, z, 0.6))
    yaw = 0 if s < 0 else 180
    at = put("lamp_post", x, ground(x, z), z, 1, yaw + dice.uniform(-8, 8))
    hook = at(0, 2.63, 0.7)
    put("lantern", hook[0], hook[1] - 0.44, hook[2], 1, dice.uniform(0, 90))
    raw_put("light", (hook[0], hook[1] - 0.28, hook[2]), (0.3, 0.5, 0.3), lamp={"color": [2.6, 1.7, 0.7], "reach": 8})
at = on_land("well", -7, 2.3, 1, 20, sink=0.0); busy.append((-7, 2.3, 1.4))
spot = at(0.3, 0.85, 0.79)
put("bucket", *spot, 0.9, 40)
for x, z, yaw in ((-14.5, 2.6, 80), (8.5, 2.7, -70), (-23, -2.6, 95)):
    busy.append((x, z, 2.2))
    at = on_land("cart", x, z, 1, yaw)
    spot = at(0.05, 0.77, -0.55); put("barrel", *spot, 0.9, dice.uniform(0, 360))
    spot = at(-0.15, 0.77, 0.35); put("crate", *spot, 0.85, yaw + dice.uniform(-15, 15))
    spot = at(-0.12, 0.77 + 0.51, 0.35); put("sack", *(spot + (0, 0.0, 0)), 0.8, dice.uniform(0, 360))
for x, z in ((1, -3), (6, -3.2), (-17.5, -3.2)):
    yaw = dice.uniform(-20, 20)
    busy.append((x, z, 1.4))
    at = on_land("table", x, z, 1, yaw)
    for n in range(3):
        put("mug", *at(-0.65 + n * 0.25 + dice.uniform(-0.04, 0.04), 0.75, dice.uniform(-0.3, 0.3)), 1, dice.uniform(0, 360))
    put("bowl", *at(0.25, 0.75, dice.uniform(-0.2, 0.2)), 1.1, 0); put("loaf", *(at(0.6, 0.754, dice.uniform(-0.2, 0.2))), 1, dice.uniform(0, 360))
at = on_land("fire_pit", -1.2, 3.2, 0.9, 0, reach=0.6); busy.append((-1.2, 3.2, 1.2))
y = ground(-1.2, 3.2)
raw_put("fire", (-1.2, y + 0.2, 3.2), (0.5, 0.1, 0.5), emitter={"effect": "fire"}, lamp={"color": [6, 2.6, 0.8], "reach": 8})
# The harbour.
for n in range(5):
    put("pier", 17.5 + n * 3, 0.95 if n else 0.95, 0, 1, 90)
deck = 1.95
for x, z in ((20, 0.8), (20.7, 0.75), (26.2, -0.85)):
    put("crate", x, deck, z, 1, dice.uniform(0, 90))
put("crate", 20.3, deck + 0.6, 0.78, 0.9, 20)
put("barrel", 23.5, deck, -0.8, 1); put("barrel", 24.2, deck, -0.75, 0.95); put("sack", 28.6, deck, 0.8, 1, 60)
put("bucket", 27.6, deck, 0.7, 1, 10)
for x, z, yaw in ((27, 2.8, 85), (30, -2.9, 100), (34.5, 3, 40)):
    at = put("boat", x, -0.24, z, 1.1, yaw)
    put("bucket", *at(0.1, 0.05, 0), 0.8, 0)
put("gull", 29.8, deck, -0.9, 1, 100); put("gull", 25.1, deck, 0.9, 1, 210); put("gull", 20.32, deck + 0.6 + 0.54, 0.8, 1, 300)
put("chest", 29.3, deck, 0.3, 0.55 / 0.619, 200)
# Trees, rocks, fences and plants on the slopes.
for x0, z0, yaw, many in ((-30, 17, 80, 7), (-6, 19, 95, 7), (-26, -19, 88, 7), (0, -20, 75, 5)):
    x, z = x0, z0
    for _ in range(many):
        dx, dz = math.sin(math.radians(yaw)), math.cos(math.radians(yaw))
        a, b = (x - dx * 1.1, z - dz * 1.1), (x + dx * 1.1, z + dz * 1.1)
        ya, yb = ground(*a), ground(*b)
        pitch = -math.degrees(math.atan2(yb - ya, 2.2))
        lift = min(ya, yb) + abs(yb - ya) / 2
        put("fence", x, min(lift, ground(x, z)) + 0.0, z, 1, yaw, pitch)
        busy.append((x, z, 1.4))
        x, z = x + dx * 2.5, z + dz * 2.5
        yaw += dice.uniform(-5, 5)
wild = lambda: (dice.uniform(-38, 14), dice.choice((-1, 1)) * dice.uniform(7, 38))
for name, many, r, low_, high_, reach, sink in (("oak", 20, 2.0, 0.8, 1.25, 0.3, 0.02), ("pine", 34, 1.4, 0.8, 1.5, 0.2, 0.02), ("rock_a", 12, 1, 0.5, 1.6, 0.3, 0.02), ("rock_b", 12, 1, 0.5, 1.6, 0.3, 0.02), ("rock_c", 12, 1, 0.5, 1.6, 0.3, 0.02), ("shrub", 22, 0.4, 1.3, 2.2, 0.05, 0), ("fern", 22, 0.6, 0.8, 1.4, 0.05, 0)):
    for _ in range(many):
        k = dice.uniform(low_, high_)
        while True:
            x, z = wild()
            if free(x, z, r * k):
                break
        on_land(name, x, z, k, reach=reach, sink=sink)
# Who lives there. `path` is where they walk.
y = 2.0
person("fisher", 28, deck, -0.2, "idle", 90); person("seller", 1, ground(1, -4.2), -4.2, "idle", 0); person("smith", -1.2, ground(-1.2, 4.6), 4.6, "idle", 180)
def path(points, wide):
    return "; ".join(f"{x} {round(y + 0.9, 2)} {z}" for x, z, y in points)
W = lambda pts: "; ".join(f"{x} {round(h + 0.9, 3)} {z}" for x, h, z in pts)
person("walker", 0, 0, 0, "walk", values={"path": W([(-25, 2, 0.6), (15, 2, 0.6), (15, 2, 1.2), (-25, 2, 1.2)]), "speed": 1.3, "turns": True})
person("walker", 0, 0, 0, "walk", values={"path": W([(12, 2, -0.7), (-24, 2, -0.7), (-24, 2, 0), (12, 2, 0)]), "speed": 1.2, "turns": True})
person("sailor", 0, 0, 0, "walk", values={"path": W([(18.6, deck, -0.1), (26.6, deck, -0.1), (26.6, deck, 0.1), (18.6, deck, 0.1)]), "speed": 1.1, "turns": True})
scene = {"format": 1, "seed": 1, "background": [0.42, 0.6, 0.85], "camera": {"position": [-6, 17, 30], "target": [2, 0, -2], "projection": {"kind": "perspective", "fov_degrees": 60}},
         "sun": {"direction": [0.45, 0.7, 0.5], "color": [2.2, 2.0, 1.7], "ambient": [0.4, 0.45, 0.55]},
         "sky": {"top": [0.16, 0.36, 0.85], "horizon": [0.62, 0.74, 0.9], "ground": [0.3, 0.27, 0.23]}, "look": {"exposure": 0.9, "glow": 0.03},
         "models": {**{it: f"glb/{it}.glb" for it in M}, **{it: f"glb/{file}.glb" for it, file in FILES.items() if it not in ("statue", "bust")}},
         "effects": {"fire": {"count": 60, "life": 0.8, "spread": 8, "speed": [0.8, 1.6], "size": [0.4, 0.1], "ragged": 1, "stretch": 2, "color": [[3, 1.5, 0.4], [2, 0.4, 0.06]], "opacity": [0.7, 0.3]}}}
head = json.dumps(scene)[:-1]
with open(f"{out}/level.json", "w") as f:
    f.write(head + ', "entities": [\n' + ",\n".join(json.dumps(it) for it in entities) + "\n]}\n")
print(len(entities), {k: v for k, v in count.items()})
