"""The images, models and letters of the scenes in this folder.

They are written each time, because the repository keeps no binary files that a program can make.
"""

import json
import math
import re
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SIDE = 64
RINGS, SECTORS = 24, 48


def png(width, height, color_at):
    """A PNG whose pixels are the four numbers that `color_at` gives for x and y."""
    rows = b"".join(b"\0" + b"".join(bytes(color_at(x, y)) for x in range(width)) for y in range(height))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows, 9))
            + chunk(b"IEND", b""))


def tile(x, y):
    """Four cells of 16 pixels: a wall, grass, and a person who stands and walks."""
    cell, x = divmod(x, 16)
    if cell == 0:
        is_joint = y % 8 == 0 or (x + 8 * (y // 8 % 2)) % 16 == 0
        return (58, 48, 56, 255) if is_joint else (150 + 6 * (x % 4), 84, 70, 255)
    if cell == 1:
        return (40, 90 + 40 * ((x * 7 + y * 5) % 4 == 0), 60, 255 if y > (x * 5) % 3 else 0)
    legs = (6 <= x < 8 or 9 <= x < 11) if cell == 2 else (4 <= x < 6 or 11 <= x < 13)
    if (x - 8) ** 2 + (y - 4) ** 2 < 14:
        return (240, 196, 150, 255)
    if 5 <= x < 12 and 7 <= y < 12:
        return (60, 90, 200, 255)
    return (40, 40, 60, 255) if y >= 12 and legs else (0, 0, 0, 0)


def relief(x, y):
    """Each cell looks to its sides near them."""
    across, up = (x % 16 - 7.5) / 12, (7.5 - y) / 12
    return (*(round(127.5 + 127.5 * it) for it in (across, up, math.sqrt(1 - across**2 - up**2))), 255)


def is_joint(x, y):
    return y % 16 < 2 or (x + 16 * (y // 16 % 2)) % 32 < 2


def brick(x, y):
    shade = 120 + (x // 32 * 31 + y // 16 * 47 + x * y % 7 * 3) % 60
    return (90, 86, 80, 255) if is_joint(x, y) else (shade + 30, shade, shade - 30, 255)


def brick_normal(x, y):
    """Bricks with round edges."""
    if is_joint(x, y):
        return (128, 128, 255, 255)
    across, down = (x + 16 * (y // 16 % 2)) % 32, y % 16
    return (128 - 60 * (across < 4) + 60 * (across > 29), 128 + 60 * (down < 4) - 60 * (down > 13), 220, 255)


def brick_surface(x, y):
    """Green is how rough it is, and blue how metallic."""
    return (255, 230 if is_joint(x, y) else 40 + 30 * (x // 32 + y // 16), 0, 255)


def cube(repeat):
    """Positions, normals and UV of the 6 sides of a cube, and its triangles."""
    vertices, triangles = [], []
    for axis in range(3):
        for side in (1, -1):
            start = len(vertices)
            for u, v in ((0, 0), (1, 0), (1, 1), (0, 1)):
                place = [0.0] * 3
                place[axis] = side / 2
                place[(axis + 1) % 3], place[(axis + 2) % 3] = (u - 0.5) * side, v - 0.5
                normal = [side * (it == axis) for it in range(3)]
                vertices.append((place, normal, (u * repeat, (1 - v) * repeat)))
            triangles += [(start, start + 1, start + 2), (start, start + 2, start + 3)]
    return vertices, triangles


def ball():
    vertices, triangles = [], []
    for ring in range(RINGS + 1):
        for sector in range(SECTORS + 1):
            down, around = math.pi * ring / RINGS, 2 * math.pi * sector / SECTORS
            normal = (math.sin(down) * math.sin(around), math.cos(down), math.sin(down) * math.cos(around))
            vertices.append(([it / 2 for it in normal], normal, (sector / SECTORS, ring / RINGS)))
    for ring in range(RINGS):
        for sector in range(SECTORS):
            corner = ring * (SECTORS + 1) + sector
            below = corner + SECTORS + 1
            triangles += [(corner, below, below + 1), (corner, below + 1, corner + 1)]
    return vertices, triangles


def glb(shape, material, pictures=()):
    vertices, triangles = shape
    parts = [b"".join(struct.pack(f"<{len(it[kind])}f", *it[kind]) for it in vertices) for kind in range(3)]
    parts += [b"".join(struct.pack("<3H", *it) for it in triangles), *pictures]
    data, views = b"", []
    for part in parts:
        views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(part)})
        data += part + b"\0" * (-len(part) % 4)
    accessors = [{"bufferView": index, "componentType": 5126, "count": len(vertices), "type": kind}
                 for index, kind in enumerate(("VEC3", "VEC3", "VEC2"))]
    accessors[0] |= {"min": [-0.5] * 3, "max": [0.5] * 3}
    accessors.append({"bufferView": 3, "componentType": 5123, "count": 3 * len(triangles), "type": "SCALAR"})
    mesh = {"attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}, "indices": 3, "material": 0}
    document = {
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [mesh]}], "materials": [material], "accessors": accessors,
        "bufferViews": views, "buffers": [{"byteLength": len(data)}],
    }
    if pictures:
        document["textures"] = [{"source": index} for index in range(len(pictures))]
        document["images"] = [{"bufferView": 4 + index, "mimeType": "image/png"}
                              for index in range(len(pictures))]
    text = json.dumps(document).encode()
    text += b" " * (-len(text) % 4)
    total = 12 + 8 + len(text) + 8 + len(data)
    return (struct.pack("<4sII", b"glTF", 2, total) + struct.pack("<I4s", len(text), b"JSON") + text
            + struct.pack("<I4s", len(data), b"BIN\0") + data)


def letters():
    """The font of the tests in Rust, which has `o`, `+`, `O` and the space."""
    code = (ROOT / "crates/forja-assets/tests/letters/mod.rs").read_text(encoding="utf-8")
    return bytes.fromhex(re.search(r'FILE: &str = "([0-9a-f\s]*)"', code)[1])


def write(folder):
    bricks = {
        "pbrMetallicRoughness": {"baseColorTexture": {"index": 0},
                                 "metallicRoughnessTexture": {"index": 2}, "metallicFactor": 0},
        "normalTexture": {"index": 1},
    }
    metal = {"pbrMetallicRoughness": {"baseColorFactor": [0.95, 0.75, 0.4, 1], "metallicFactor": 1,
                                      "roughnessFactor": 0.12}}
    textures = [png(SIDE, SIDE, it) for it in (brick, brick_normal, brick_surface)]
    files = {
        "tiles.png": png(64, 16, tile),
        "relief.png": png(64, 16, relief),
        "bricks.glb": glb(cube(4), bricks, textures),
        "metal.glb": glb(ball(), metal),
        "letters.ttf": letters(),
        **{name: (ROOT / "examples/drawn" / name).read_bytes() for name in ("drawn.wgsl", "ink.wgsl")},
    }
    for name, data in files.items():
        (folder / name).write_bytes(data)
