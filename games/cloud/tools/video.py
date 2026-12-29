"""How much video the maps of the engine save. video.py ENCODE FOLDER"""
import json, os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
import numpy as np
from know import Play

encode, folder = sys.argv[1:3]
p = Play(folder)
w, h, size = p.w, p.h, p.w * p.h * 3 // 2
raw = np.memmap(folder + '/yuv', np.uint8, 'r').reshape(-1, size)[:, :w * h].reshape(-1, h, w)
people = np.load(folder + '/people.npy')
SKIP = 10  # The first pictures fill the screen for the first time.

def one(job):
    name, kbps, preset, me, reach, hints, imp = job
    out = f'{folder}/{name}-{kbps}.h264'
    r = subprocess.run([encode, folder + '/yuv', out, str(w), str(h), '60', str(kbps), preset, me, str(reach),
        folder + '/hints' if hints else '-', folder + '/importance' if imp else '-'], capture_output=True, text=True)
    about = json.loads(r.stderr.strip().splitlines()[-1])
    d = subprocess.Popen(['ffmpeg', '-v', 'error', '-i', out, '-f', 'rawvideo', '-pix_fmt', 'yuv420p', '-'], stdout=subprocess.PIPE)
    every, on = [], []
    for i in range(p.count):
        got = np.frombuffer(d.stdout.read(size), np.uint8)[:w * h].reshape(h, w)
        e = (got.astype(np.int32) - raw[i]) ** 2
        if i >= SKIP:
            every.append(e.mean())
            if people[i].any(): on.append(e[people[i]].mean())
    os.remove(out)
    speed = np.hypot(*np.fromfile(folder + '/hints', np.int16).reshape(p.count, -1, 2).transpose(2, 0, 1) / 4)[SKIP:]
    quick = np.median(speed, 1) > 30
    db = lambda e: 10 * np.log10(255 ** 2 / np.maximum(e, 1e-3))
    every = db(np.array(every))
    return dict(name=name, kbps=kbps, real=about['kbps'], db=every.mean(), worst=np.percentile(every, 5), quick=every[quick].mean() if quick.any() else 0, people=db(np.array(on)).mean(), ms=about['encode_ms'])

def saved(a, b, key='db'):
    """Bjontegaard: how much less data b needs than a for the same quality, in %."""
    ra, rb = (np.log([x['real'] for x in s]) for s in (a, b))
    qa, qb = ([x[key] for x in s] for s in (a, b))
    lo, hi = max(min(qa), min(qb)), min(max(qa), max(qb))
    if lo >= hi: return None
    at = np.linspace(lo, hi, 100)
    curve = lambda q, r: np.interp(at, *map(np.array, zip(*sorted(zip(q, r)))))
    return round((1 - np.exp((curve(qb, rb) - curve(qa, ra)).mean())) * 100, 1)

rates = [4000, 8000, 15000, 25000]
modes = {  # preset, search, reach, hints, importance
    'plain': ('superfast', 'dia', 16, 0, 0), 'hints': ('superfast', 'dia', 16, 1, 0),
    'wide': ('superfast', 'umh', 64, 0, 0), 'wide+hints': ('superfast', 'umh', 64, 1, 0),
    'importance': ('superfast', 'dia', 16, 0, 1), 'both': ('superfast', 'dia', 16, 1, 1)}
with ThreadPoolExecutor(3) as pool:
    done = list(pool.map(one, [(n, r) + m for n, m in modes.items() for r in rates]))
by = {n: [d for d in done if d['name'] == n] for n in modes}
for n, s in by.items():
    print(folder[-6:], n.ljust(11), ' '.join(f"{x['real']:.0f}k {x['db']:.2f}/{x['worst']:.1f}/{x['people']:.2f}dB {x['ms']:.1f}ms" for x in s),
          '| saved vs plain', saved(by['plain'], s), 'people', saved(by['plain'], s, 'people'), '| fast turns', [round(float(x['quick']), 1) for x in s], saved(by['plain'], s, 'quick') if s[0]['quick'] else '', '| vs wide', saved(by['wide'], s), flush=True)
