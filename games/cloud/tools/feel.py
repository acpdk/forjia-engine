"""How far things are from their place, how much of the picture is wrong, and what the small depth takes to send.
feel.py ENCODE FOLDER"""
import json, os, subprocess, sys
import numpy as np
encode, folder = sys.argv[1:3]
sys.argv = ['warp', folder]
import io, contextlib
import warp
from warp import p, edge
# The small depth as a video of 320x180.
code = lambda m: np.round(np.clip(.3 / m[2::4, 2::4], 0, 1) ** .5 * 235 + 16 * 0).astype(np.uint8)
gray = np.full(320 * 90, 128, np.uint8).tobytes()
with open(folder + '/deep.yuv', 'wb') as f:
    for i in range(p.count): f.write(code(p.metres(i)).tobytes() + gray)
decoded = {}
for kbps in (500, 1500):
    r = subprocess.run([encode, folder + '/deep.yuv', folder + '/deep.264', '320', '180', '60', str(kbps), 'superfast', '-', '0', '-', '-'], capture_output=True, text=True)
    out = subprocess.run(['ffmpeg', '-v', 'error', '-i', folder + '/deep.264', '-f', 'rawvideo', '-pix_fmt', 'yuv420p', '-'], capture_output=True).stdout
    decoded[kbps] = (json.loads(r.stderr.splitlines()[-1])['kbps'], np.frombuffer(out, np.uint8).reshape(-1, 270, 320)[:, :180])
def metres(kbps, i):
    q = decoded[kbps][1][i].astype(np.float32) / 235
    return np.minimum(.3 / np.maximum(q ** 2, 3e-4), p.far).repeat(4, 0).repeat(4, 1).astype(np.float32)
gy, gx = np.mgrid[0:p.h, 0:p.w]
for delay in (3, 6, 9):
    rows = []
    for now in range(12, p.count, 8):
        old = now - delay
        true = p.rgba[now, ..., :3].astype(np.float32)
        x, y, _ = p.seen_from(now, old)
        tx, ty, _ = p.seen_from(now, old, np.full((p.h, p.w), 1, np.float32), turn_only=True)
        wrong = lambda i: (np.abs(i - true).max(-1)[edge] > 40).mean() * 100
        full, out, _ = warp.moved(old, now, p.metres(old))
        rows.append([np.median(np.hypot(x - gx, y - gy)), np.median(np.hypot(x - tx, y - ty)), wrong(p.rgba[old, ..., :3].astype(np.float32)),
            wrong(warp.turned(old, now)[0]), wrong(full), *(wrong(warp.moved(old, now, metres(k, old))[0]) for k in decoded), out[edge].mean() * 100])
    r = np.array(rows).mean(0)
    print(folder[-6:], round(delay / .06), 'ms: things away px: old %.0f, after turn only %.0f | clearly wrong %%: old %.0f turn %.0f depth %.0f, sent depth %s | outside inner 80%%: %.1f' % (*r[:5], [(d[0], round(float(x))) for d, x in zip(decoded.values(), r[5:7])], r[7]), flush=True)
