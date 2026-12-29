# Experiment: a game played in the cloud

Not for merging. Question: the game runs in a server and the player gets video. What can an engine made for it do better than
a service that captures finished games?

Linux x86-64, 4 cores, no graphics card, no real network. Scene: a yard with people, 1280x720, 60 pictures per second,
160 pictures for each camera: `still`, `eyes` (walks, and turns 60 degrees in 0.25 s) and `behind` (goes around a person).

## 1. Wait in the server

From a press until its video is ready. One run of 16 s and about 372 presses for each. Drawing is pretended to take
8 ms (6 at 120) and compressing 5 ms. The rest is real time. Mean / 95 %, in milliseconds:

| Mode | 60 per second | 120 per second |
|---|---|---|
| `ordinary`: input at the turn of a screen, captured at the next | 29.9 / 37.4 | 17.4 / 21.3 |
| `late`: begins as late as is safe, in a simple copy of what `play` does | 25.1 / 32.7 | not measured |
| `direct`: no screen, compressed once drawn | 21.2 / 28.9 | 15.1 / 19.0 |

## 2. Video with what the engine knows

x264 `superfast`, `zerolatency`, constant rate at 4, 8, 15 and 25 Mbps. Data saved for the same PSNR (Bjontegaard):

| Map | `eyes` | `behind` | `still` |
|---|---|---|---|
| Hints of where each block was | 1.0 % (5.6 % in the fast turns) | -0.2 % | -0.3 % |
| No hints, but a wider search | 1.2 % (5.7 %) | -0.1 % | -0.6 % |
| Importance, measured only on people | 48 % | 45 % | 34 % |
| The same map, measured on the whole picture | -6 % | -8 % | -12 % |

People are 2 to 4 % of the picture. They get better because everything else gets a little worse.

## 3. Moving the old picture to the new camera

An old picture against the true one, in the inner 80 % of each side. "Wrong": a colour differs by more than 40 of 255.

| Camera, delay | Old as it is | Only turned | With depth | With the depth compressed to 0.45 Mbps |
|---|---|---|---|---|
| `eyes`, 50 ms | 38 % wrong, things 41 pixels away | 26 %, 6 | 3 % | 3 % |
| `eyes`, 100 ms | 46 %, 76 | 37 %, 12 | 5 % | 6 % |
| `eyes`, 150 ms | 49 %, 113 | 42 %, 20 | 8 % | 9 % |
| `behind`, 50 ms | 37 %, 23 | 41 %, 18 | 4 % | 4 % |
| `behind`, 100 ms | 45 %, 46 | 48 %, 36 | 7 % | 8 % |
| `behind`, 150 ms | 50 %, 69 | 52 %, 55 | 9 % | 12 % |

- A turn needs no depth. Steps of the camera do.
- It assumes that the device knows exactly where the camera is. After a crash, a shove or a wall it would not.
- The colours were not compressed. People, shots and jumps stay as late as before.
- In a fast turn the side that enters was never sent: 4 % of the inner picture at 100 ms on average. A wider picture would cover it, and
  costs more to draw and send. That cost was not measured.

## Not measured

A real network (distance, lost packets, wifi), a graphics card and its encoder, HEVC and AV1, the time to
decode and to correct on a phone, what players feel, and other scenes. PSNR is not what an eye sees.

## Run

    git clone https://code.videolan.org/videolan/x264.git && cd x264 && git apply ../games/cloud/tools/x264-hints.patch
    ./configure --enable-static --disable-cli && make && gcc -O2 -I. ../games/cloud/tools/encode.c -o encode libx264.a -lm -lpthread -ldl
    target/optimized/cloud serve ordinary|late|direct 60 16 256 144 8 ENCODE
    target/optimized/cloud record SCENE still|eyes|behind 160 1280 720 FOLDER
    python3 games/cloud/tools/know.py FOLDER
    python3 games/cloud/tools/video.py ENCODE FOLDER
    python3 games/cloud/tools/feel.py ENCODE FOLDER
