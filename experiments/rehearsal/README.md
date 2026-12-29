# Experiment: rehearse the game to lower the resolution before a stutter

Not for `main`. The question: if programs play a level many times and learn where pictures take long, is the
resolution chosen better than by `resolution.rs` (PR 82), which reacts after three late pictures?

**Answer: no.** The time of the pictures just before says more than the place. A controller that looks at the
last four pictures and corrects each new one leaves about a fifth of the avoidable late pictures of PR 82, and
the map adds almost nothing to it.

## How it was measured

- `village.py` writes a village with places that are expensive in different ways: smoke, lamps with shadows, water, plants.
  `games/rehearsal` walks through it, each seed another way. A crowd and explosions come at random; seeds
  such as `c7` leave them out, which is the best case for the idea. The sun has no shadows, because in a
  software driver they hide what the pixels cost.
- `trace` draws every picture of a play at 640 x 360 and writes what it took. One in ten is also drawn at 0.75 and 0.5.
- `contest` plays those times again with each way to choose the resolution. `engine` is the code of
  `resolution.rs` itself. `quick` takes the longest of the last 4 pictures. `learnt` takes the map as it is.
  `adjusted` multiplies the map by how much slower this computer was in the last 60 pictures. `both` takes the
  longest of `quick` and `adjusted`. `perfect` knows the future.
- 16 rehearsals (84 in one case), and other seeds for the plays that count. The time that a picture has
  is a multiple of the middle time at the whole size, because no software driver reaches 60 per second.

## Results

Late pictures that fewer pixels would have avoided, in percent of all. In brackets, the middle share of the width that was drawn.
A picture has 1.6 middle times, and each way aims at 0.8 of it.

| Plays | engine | quick | adjusted | both |
|---|---|---|---|---|
| Crowd and explosions, 6 plays, 7,020 pictures | 1.00 (0.81) | 0.16 (0.81) | 1.78 (0.85) | 0.13 (0.79) |
| Only the place matters, 4 plays, 4,680 pictures, 84 rehearsals | 2.03 (0.79) | 0.43 (0.83) | 1.42 (0.91) | 0.39 (0.81) |
| SwiftShader, 2 plays, 940 pictures, its own map | 1.81 (0.66) | 0.85 (0.80) | 3.62 (0.93) | 0.74 (0.80) |
| SwiftShader, with the map of llvmpipe | 1.81 (0.66) | 0.85 (0.80) | 2.34 (0.90) | 0.64 (0.77) |

- Another 11.9 percent (crowd) and 3.8 percent (only the place) are late even with half the width. No way to choose helps them.
- Middle error of what a picture will take: 5 percent from the picture before, 35 percent from the place with a
  crowd, 18 to 25 percent from the place without one. To say always the same is wrong by 39 and 20 percent.
- With other targets, so that sharpness is equal, `both` stays on the line of `quick`. `adjusted` alone
  wins only without random things and above 0.9 of the width.
- A map from another computer works as well as its own if it is adjusted. Without that it is useless: from the slow one
  (6 to 8 times slower) the fast one always draws half the width, and the slow one never lowers anything.
- The places to repair: without random things, the 5 worst places of the rehearsals (8 percent of the time) had 53 percent of the
  slow pictures of the new plays. With them, 26 percent in 12 percent of the time.

## What is not known

- No graphics card was used. `--less-fixed 4` imitates one where pixels matter more, with the same order of results.
- `quick` moves the size 5 to 10 times more than `engine`, a little in each picture. Nobody has looked at whether it is seen.
- `quick` was told how much of a picture depends on its pixels, the middle of the tests; the engine would have to measure it.
- Times were played again and not drawn live with each choice. Camera cuts and the start of a level were not
  tried: there the picture before says nothing, and a map might help.

## Others

- Redout did this in a shipped game: a program drives each track and the resolution of each piece of 150 m is
  saved. It knows one console, and its tracks have no detours: https://34bigthings.com/redout-a-technical-analysis-on-the-offline-dynamic-resolution-scaler/
- Unreal chooses from the last pictures: https://dev.epicgames.com/documentation/unreal-engine/dynamic-resolution-in-unreal-engine
- RELINE teaches an agent to find where a game is slow, to repair it: https://arxiv.org/abs/2201.06865

## Again

The models are CC0, from Poly Haven, and are not here.

    python3 village.py MODELS SCENES 1 2 c1 c2
    bash collect.sh PROGRAM SCENES INPUTS OUT lava "1 2" "21 22"
    PROGRAM contest --train OUT/lava-train-1.txt,OUT/lava-train-2.txt --test OUT/lava-test-21.txt | python3 table.py
    python3 places.py OUT
