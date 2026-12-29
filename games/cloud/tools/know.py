"""What the engine knows of each recorded picture: steps of each pixel, and the maps for the encoder."""
import json, sys
import numpy as np

class Play:
    def __init__(self, folder):
        self.folder = folder
        a = json.load(open(folder + '/about.json'))
        self.w, self.h, self.near, self.far = a['width'], a['height'], a['near'], a['far']
        self.cams, self.count = a['cameras'], len(a['cameras'])
        self.f = 1 / np.tan(np.radians(a['fov']) / 2)
        w, h = self.w, self.h
        shape = (self.count, h, w)
        self.rgba = np.memmap(folder + '/rgba', np.uint8, 'r', shape=shape + (4,))
        self.depth = np.memmap(folder + '/depth', np.float32, 'r', shape=shape)
        self.moves = np.memmap(folder + '/moves', np.float16, 'r', shape=shape + (4,))
        x, y = np.meshgrid((np.arange(w) + .5) / w * 2 - 1, 1 - (np.arange(h) + .5) / h * 2)
        self.rays = np.stack([x * w / h / self.f, y / self.f, -np.ones_like(x)], -1).astype(np.float32)

    def basis(self, i):
        """Rows are right, up and back; and the place."""
        p, t = (np.array(self.cams[i][k], float) for k in ('position', 'target'))
        back = (p - t) / np.linalg.norm(p - t)
        right = np.cross([0, 1, 0], back); right /= np.linalg.norm(right)
        return np.stack([right, np.cross(back, right), back]).astype(np.float32), p.astype(np.float32)

    def metres(self, i):
        d = self.depth[i]
        return self.near * self.far / (self.far - d * (self.far - self.near))

    def seen_from(self, i, j, metres=None, turn_only=False):
        """Where each pixel of i is seen by the camera of j, in pixels, and how far away."""
        (a, pa), (b, pb) = self.basis(i), self.basis(j)
        m = self.metres(i) if metres is None else metres
        world = (self.rays * m[..., None]) @ a
        if not turn_only: world = world + (pa - pb)
        v = world @ b.T
        z = np.maximum(-v[..., 2], 1e-3)
        x = (v[..., 0] * self.f * self.h / self.w / z + 1) / 2 * self.w - .5
        y = (1 - v[..., 1] * self.f / z) / 2 * self.h - .5
        return x, y, -v[..., 2]

    def steps(self, i):
        """From each pixel of i to where it was in i - 1, in pixels."""
        x, y, _ = self.seen_from(i, i - 1)
        gy, gx = np.mgrid[0:self.h, 0:self.w]
        dx, dy = x - gx, y - gy
        m = np.asarray(self.moves[i], np.float32)
        on = m[..., 3] > 0
        return np.where(on, m[..., 0] * self.w, dx), np.where(on, m[..., 1] * self.h, dy), on

def blocks(a): 
    h, w = a.shape
    return a.reshape(h // 16, 16, w // 16, 16).swapaxes(1, 2).reshape(h // 16, w // 16, 256)

if __name__ == '__main__':
    p = Play(sys.argv[1])
    people = np.zeros((p.count, p.h, p.w), bool)
    with open(p.folder + '/hints', 'wb') as hints, open(p.folder + '/importance', 'wb') as imp, open(p.folder + '/yuv', 'wb') as out:
        big = []
        for i in range(p.count):
            r, g, b = (p.rgba[i, ..., c].astype(np.int32) for c in range(3))
            out.write(((66 * r + 129 * g + 25 * b + 4224) >> 8).astype(np.uint8).tobytes())
            half = lambda c: (c[::2, ::2] + c[1::2, ::2] + c[::2, 1::2] + c[1::2, 1::2] + 2) >> 2
            r, g, b = half(r), half(g), half(b)
            out.write(((-38 * r - 74 * g + 112 * b + 32896) >> 8).astype(np.uint8).tobytes())
            out.write(((112 * r - 94 * g - 18 * b + 32896) >> 8).astype(np.uint8).tobytes())
            dx, dy, on = p.steps(max(i, 1))
            people[i] = on
            mv = np.stack([np.median(blocks(dx), -1), np.median(blocks(dy), -1)], -1)
            big.append(np.hypot(mv[..., 0], mv[..., 1]).max())
            hints.write(np.clip(np.round(mv * 4), -2000, 2000).astype(np.int16).tobytes())
            share = blocks(on.astype(np.float32)).mean(-1)
            imp.write(np.where(share > .1, -4., 1.).astype(np.float32).tobytes())
    np.save(p.folder + '/people.npy', people)
    print(p.folder, 'fastest step in pixels: median %.0f, most %.0f' % (np.median(big), max(big)), 'people %.1f%%' % (people.mean() * 100))
