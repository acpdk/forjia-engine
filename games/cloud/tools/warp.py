"""Moves an old picture to where the camera is now, and compares it with the true one. warp.py FOLDER [PICTURE.png]"""
import json, sys
import numpy as np
from know import Play

p = Play(sys.argv[1])
gy, gx = np.mgrid[0:p.h, 0:p.w].astype(np.float32)

def sample(img, x, y):
    out = (x < 0) | (y < 0) | (x > p.w - 1) | (y > p.h - 1)
    x, y = np.clip(x, 0, p.w - 1.001), np.clip(y, 0, p.h - 1.001)
    i, j = x.astype(int), y.astype(int); a, b = (x - i)[..., None], (y - j)[..., None]
    return (img[j, i] * (1 - a) + img[j, i + 1] * a) * (1 - b) + (img[j + 1, i] * (1 - a) + img[j + 1, i + 1] * a) * b, out

def splat(old, now, metres):
    x, y, z = p.seen_from(old, now, metres)
    good = z > p.near
    x, y, z = x[good], y[good], z[good]
    deep = np.full(p.h * p.w, np.inf, np.float32)
    for dx in (0, 1):
        for dy in (0, 1):
            i, j = np.floor(x).astype(int) + dx, np.floor(y).astype(int) + dy
            k = (i >= 0) & (j >= 0) & (i < p.w) & (j < p.h)
            np.minimum.at(deep, j[k] * p.w + i[k], z[k])
    return deep.reshape(p.h, p.w)

def moved(old, now, metres):
    deep = splat(old, now, metres)
    empty = np.isinf(deep)
    for _ in range(200):  # What was hidden takes the farthest thing beside it.
        hole = np.isinf(deep)
        if not hole.any(): break
        far = np.full_like(deep, -1)
        q = np.pad(np.where(hole, -1, deep), 1, constant_values=-1)
        for a, b in ((0, 1), (2, 1), (1, 0), (1, 2)):
            far = np.maximum(far, q[a:a + p.h, b:b + p.w])
        deep = np.where(hole & (far > 0), far, deep)
    deep[np.isinf(deep)] = p.far
    x, y, _ = p.seen_from(now, old, deep)
    img, out = sample(p.rgba[old, ..., :3].astype(np.float32), x, y)
    return img, out, empty & ~out

def turned(old, now):
    x, y, _ = p.seen_from(now, old, np.full((p.h, p.w), 1, np.float32), turn_only=True)
    return sample(p.rgba[old, ..., :3].astype(np.float32), x, y)

def small(m):
    """The depth as it would be sent: a quarter of each side, and 8 bits of its inverse."""
    q = np.round(np.clip(1 / m[2::4, 2::4] / (1 / .3), 0, 1) ** .5 * 255) / 255
    return np.minimum(1 / np.maximum(q ** 2 / .3, 1e-4), p.far).repeat(4, 0).repeat(4, 1).astype(np.float32)

db = lambda a, b: 10 * np.log10(255 ** 2 / max(((a - b) ** 2).mean(), 1e-3))
edge = (slice(p.h // 10, -(p.h // 10)), slice(p.w // 10, -(p.w // 10)))
def main():
    for delay in (3, 6, 9):
        rows = []
        for now in range(12, p.count, 8):
            old = now - delay
            true = p.rgba[now, ..., :3].astype(np.float32)
            stale = p.rgba[old, ..., :3].astype(np.float32)
            turn, tout = turned(old, now)
            full, out, holes = moved(old, now, p.metres(old))
            less, _, _ = moved(old, now, small(p.metres(old)))
            rows.append([db(i[edge], true[edge]) for i in (stale, turn, full, less)] + [db(stale, true), db(full, true), out.mean() * 100, holes[edge].mean() * 100])
            if delay == 6 and len(sys.argv) > 2 and now == int(sys.argv[3]):
                from PIL import Image
                Image.fromarray(np.vstack([np.hstack([stale, turn]), np.hstack([full, true])]).clip(0, 255).astype(np.uint8)).save(sys.argv[2])
        r = np.array(rows)
        names = ['old', 'turn only', 'with depth', 'small depth', 'old whole', 'depth whole', 'outside %', 'hidden %']
        print(p.folder[-6:], round(delay / 60 * 1000), 'ms', {n: [round(float(x), 1) for x in (r[:, k].mean(), np.percentile(r[:, k], 90 if k > 5 else 10))] for k, n in enumerate(names)}, flush=True)

if __name__ == '__main__': main()
