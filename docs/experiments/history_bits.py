"""Mean of 16 pictures kept with few bits, while the light goes from A to B and stays, with and without noise.

Prints the mean mistake and its spread, in levels of 255: "chance" rounds up or down by chance."""
import numpy as np
r=np.random.default_rng(1);n=20000
def run(bits,mode,A,B,noise):
  L=2**bits-1 if bits else 0
  h=np.full(n,A);e=[]
  for t in range(200):
    x=B+r.normal(0,noise,n);h=h+(x-h)/16
    if L: h=np.floor(h*L+(r.random(n) if mode=="chance" else .5))/L
    if t>=150:e.append(h.copy())
  e=np.array(e);return (e.mean()-B)*255,(e-B).std()*255
for noise in(0,.02):
  for A,B in((.10,.115),(.5,.52)):
    print("noise",noise,A,B,{f"{b or '16f'}{m}":tuple(round(float(v),2) for v in run(b,m,A,B,noise)) for b,m in((0,""),(8,""),(8,"chance"),(10,""),(10,"chance"))})
