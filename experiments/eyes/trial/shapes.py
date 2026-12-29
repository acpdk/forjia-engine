"""Models of the hill village, made by code: GLB files whose shape the level file does not tell."""
import json, math, struct
import numpy as np


class Mesh:
    def __init__(self):
        self.parts = {}

    def add(self, color, triangles):
        self.parts.setdefault(tuple(color), []).append(np.asarray(triangles, float).reshape(-1, 3, 3))
        return self

    def box(self, color, middle, size, yaw=0, tilt=0):
        x, y, z = np.array(size) / 2
        c = np.array([[-x, -y, -z], [x, -y, -z], [x, y, -z], [-x, y, -z], [-x, -y, z], [x, -y, z], [x, y, z], [-x, y, z]])
        quads = [(4, 5, 6, 7), (1, 0, 3, 2), (5, 1, 2, 6), (0, 4, 7, 3), (7, 6, 2, 3), (0, 1, 5, 4)]
        t = [c[list(q)][list(k)] for q in quads for k in ((0, 1, 2), (0, 2, 3))]
        return self.add(color, np.array(t) @ turn(yaw, tilt).T + np.array(middle))

    def lathe(self, color, base, profile, sides=12, lean=(0, 0)):
        """`profile`: radius and height, from the lowest to the highest."""
        rings = [[(r * math.sin(a) + lean[0] * h, h, r * math.cos(a) + lean[1] * h) for a in np.linspace(0, 2 * math.pi, sides, endpoint=False)] for r, h in profile]
        t = []
        for low, high in zip(rings, rings[1:]):
            for i in range(sides):
                j = (i + 1) % sides
                t += [(low[i], low[j], high[j]), (low[i], high[j], high[i])]
        for ring, h, way in ((rings[0], profile[0][1], -1), (rings[-1], profile[-1][1], 1)):
            m = (lean[0] * h, h, lean[1] * h)
            for i in range(sides):
                j = (i + 1) % sides
                t.append((m, ring[i], ring[j])[::way] if way < 0 else (m, ring[i], ring[j]))
        t = np.array(t)
        area = np.linalg.norm(np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]), axis=1)
        return self.add(color, t[area > 1e-9] + np.array(base))

    def ball(self, color, middle, radii, rough=0, dice=None, rings=6, sides=10):
        profile = [(math.cos(a), math.sin(a)) for a in np.linspace(-math.pi / 2, math.pi / 2, rings)]
        ball = Mesh().lathe(color, (0, 0, 0), profile, sides).triangles()
        if rough:
            keys = {}
            for p in ball.reshape(-1, 3):
                k = tuple(np.round(p, 4))
                p *= keys.setdefault(k, 1 + dice.uniform(-rough, rough))
        return self.add(color, ball * np.array(radii) + np.array(middle))

    def triangles(self):
        return np.concatenate([t for parts in self.parts.values() for t in parts])

    def write(self, path):
        data, views, access, prims, mats = b"", [], [], [], []
        for color, parts in self.parts.items():
            t = np.concatenate(parts).astype("<f4")
            n = np.cross(t[:, 1] - t[:, 0], t[:, 2] - t[:, 0])
            n = np.repeat((n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12))[:, None], 3, 1).astype("<f4")
            i = np.arange(len(t) * 3, dtype="<u4")
            for array, kind, count in ((t.reshape(-1, 3), "VEC3", len(t) * 3), (n.reshape(-1, 3), "VEC3", len(t) * 3), (i, "SCALAR", len(i))):
                views.append({"buffer": 0, "byteOffset": len(data), "byteLength": array.nbytes})
                it = {"bufferView": len(views) - 1, "componentType": 5125 if kind == "SCALAR" else 5126, "count": count, "type": kind}
                if kind == "VEC3":
                    it |= {"min": array.min(0).tolist(), "max": array.max(0).tolist()}
                access.append(it)
                data += array.tobytes()
            k = len(access)
            prims.append({"attributes": {"POSITION": k - 3, "NORMAL": k - 2}, "indices": k - 1, "material": len(mats)})
            mats.append({"pbrMetallicRoughness": {"baseColorFactor": [*color, 1], "metallicFactor": 0, "roughnessFactor": 0.9}})
        doc = {"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}], "meshes": [{"primitives": prims}],
               "materials": mats, "buffers": [{"byteLength": len(data)}], "bufferViews": views, "accessors": access}
        text = json.dumps(doc).encode()
        text += b" " * (-len(text) % 4)
        with open(path, "wb") as f:
            f.write(struct.pack("<III", 0x46546C67, 2, 28 + len(text) + len(data)) + struct.pack("<II", len(text), 0x4E4F534A) + text
                    + struct.pack("<II", len(data), 0x004E4942) + data)


def turn(yaw=0, pitch=0):
    """Around x first and around y then, in degrees, as the engine does."""
    a, b = math.radians(yaw), math.radians(pitch)
    y = np.array([[math.cos(a), 0, math.sin(a)], [0, 1, 0], [-math.sin(a), 0, math.cos(a)]])
    x = np.array([[1, 0, 0], [0, math.cos(b), -math.sin(b)], [0, math.sin(b), math.cos(b)]])
    return y @ x
