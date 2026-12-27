#!/usr/bin/env python3
"""Writes the coin of the example: a small GLB with its texture inside, and nothing else.

Usage: python3 scripts/make_coin.py games/minimal/scenes/models/coin.glb
"""
import json
import math
import struct
import sys
import zlib

SIDES = 32
RADIUS = 0.5
HALF_THICKNESS = 0.08
PIXELS = 64


def png():
    """Gold with a darker ring and a darker bar, so its front is easy to recognise."""
    rows = b""
    for y in range(PIXELS):
        rows += b"\0"
        for x in range(PIXELS):
            across, down = (x + 0.5) / PIXELS * 2 - 1, (y + 0.5) / PIXELS * 2 - 1
            is_dark = 0.72 < math.hypot(across, down) < 0.82 or max(abs(across) * 3, abs(down)) < 0.5
            rows += bytes((176, 104, 16) if is_dark else (255, 200, 60))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", PIXELS, PIXELS, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def coin():
    """Positions, normals, UV and triangles of a cylinder that looks at +z and -z."""
    vertices, triangles = [], []
    ring = [(math.cos(2 * math.pi * i / SIDES), math.sin(2 * math.pi * i / SIDES)) for i in range(SIDES)]
    for side in (1, -1):
        start = len(vertices)
        for x, y in ring:
            vertices.append(((x * RADIUS, y * RADIUS, side * HALF_THICKNESS), (0, 0, side),
                             (0.5 + side * x / 2, 0.5 - y / 2)))
        for i in range(1, SIDES - 1):
            triangles.append((start, start + i, start + i + 1)[::side])
    start = len(vertices)
    for x, y in ring:
        for side in (1, -1):
            vertices.append(((x * RADIUS, y * RADIUS, side * HALF_THICKNESS), (x, y, 0), (0.5, 0.02)))
    for i in range(SIDES):
        front, back = start + 2 * i, start + 2 * i + 1
        next_front, next_back = start + 2 * ((i + 1) % SIDES), start + 2 * ((i + 1) % SIDES) + 1
        triangles += [(front, back, next_back), (front, next_back, next_front)]
    return vertices, triangles


def main():
    vertices, triangles = coin()
    parts = [
        b"".join(struct.pack("<3f", *vertex[0]) for vertex in vertices),
        b"".join(struct.pack("<3f", *vertex[1]) for vertex in vertices),
        b"".join(struct.pack("<2f", *vertex[2]) for vertex in vertices),
        b"".join(struct.pack("<3H", *triangle) for triangle in triangles),
        png(),
    ]
    data, views = b"", []
    for part in parts:
        views.append({"buffer": 0, "byteOffset": len(data), "byteLength": len(part)})
        data += part + b"\0" * (-len(part) % 4)
    size = [RADIUS, RADIUS, HALF_THICKNESS]
    count = len(vertices)
    document = {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{
            "attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}, "indices": 3, "material": 0}]}],
        "materials": [{"pbrMetallicRoughness": {
            "baseColorTexture": {"index": 0}, "metallicFactor": 0.6, "roughnessFactor": 0.35}}],
        "textures": [{"source": 0}],
        "images": [{"bufferView": 4, "mimeType": "image/png"}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": count, "type": "VEC3",
             "min": [-side for side in size], "max": size},
            {"bufferView": 1, "componentType": 5126, "count": count, "type": "VEC3"},
            {"bufferView": 2, "componentType": 5126, "count": count, "type": "VEC2"},
            {"bufferView": 3, "componentType": 5123, "count": 3 * len(triangles), "type": "SCALAR"}],
        "bufferViews": views,
        "buffers": [{"byteLength": len(data)}],
    }
    text = json.dumps(document, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    total = 12 + 8 + len(text) + 8 + len(data)
    with open(sys.argv[1], "wb") as file:
        file.write(struct.pack("<4sII", b"glTF", 2, total) + struct.pack("<I4s", len(text), b"JSON") + text)
        file.write(struct.pack("<I4s", len(data), b"BIN\0") + data)


if __name__ == "__main__":
    main()
