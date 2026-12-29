# Experiment: ask why something happened

Not for `main`. The question: can an agent ask why the player died and get the exact chain of causes?

**Result: do not put it in the engine now.** An agent that repairs faults did not do better with it: see
[Does it help an agent](#does-it-help-an-agent). Repeating the play when somebody asks works and costs almost nothing until then.
The chain is good for what rules write. It is not good enough for physics or for things that never happen.

## How it works

1. The play is repeated from its scene and inputs, now with notes: which line of the rules took each entity
   or the state to change it (`#[track_caller]`), and which value changed. Equal changes in a row are one.
2. From the question backwards, the tick of each change is played again with one thing different: an entity
   removed, a value put back, a control let go, another random number, another clock. If the result is
   different, that thing is a cause. `maybe` marks a change of the same tick, which cannot be tried alone.

`cargo run -p why --profile optimized -- faults [ID...]` and `-- cost minimal|lift|crowd100|crowd1000|crates`.

## Faults put on purpose

The faults were written before the code that answers. After the first run the question or the length of four
(m2, m3, l2, l4) changed, because the game did not show the fault. The code was adjusted with the 14 `tuned`
ones and frozen before the 6 `held_out` ones ran. The same agent wrote the faults and the code.
Found = the chain has the faulty line, the line that it governs at most 2 lines away, or the faulty value of the scene.

| | Found | Not found |
|---|---|---|
| tuned | m1 m2 m4 m5 m7 l1 l2 l3 (8 of 14) | m3 m6 m8 l4 l5 l6 |
| held out | h1 h4 (2 of 5) | h2 h3 h5 |

h6 is not counted: the guard never caught the player, so there was nothing to explain. For l4 the program
prints `within 2 lines: true`, but by chance: the chain does not explain the fault, so it counts as not found.

| Kind of fault | Found | | Game | Found |
|---|---|---|---|---|
| a line writes a wrong value | 6 of 7 | | `minimal`, without physics | 7 of 10 |
| a line decides or computes wrongly | 3 of 6 | | `lift`, with physics | 3 of 9 |
| a value of the scene | 1 of 3 | | | |
| something never happens | 0 of 3 | | | |

The 19 answers take 146 to 2,695 bytes (middle 751) and 5 to 76 ms. In all of them, a tick repeated without
changes gave the same as in the play.

## Cost

A play that asks nothing, against `main` at 0e0c853, in instructions per tick (callgrind):

| | main | branch |
|---|---|---|
| `minimal` | 11,503 | 11,616 (+1.0%) |
| `lift` | 63,647 | 63,777 (+0.2%) |
| 1,000 entities moved by rules | 1,715,808 | 1,723,965 (+0.5%) |
| 300 crates with physics | 1,878,128 | 1,876,967 (-0.1%) |

By the clock (3 rounds of 15 plays) `minimal` and `lift` are within 3%, the 1,000 entities are 1% to 3% slower,
and the 300 crates about 5% slower, with as many instructions. Why is not known. No memory is kept but two empty options.

To ask, or to keep the notes always:

| | Play | With notes | Then the answer | Notes |
|---|---|---|---|---|
| `minimal`, 3,366 ticks | 0.005 s | 0.054 s | 0.018 s | 0.01 MB |
| `lift`, 72,000 ticks | 0.40 s | 2.0 s | 0.04 s | 0.11 MB |
| 100 entities, 5,013 ticks | 0.08 s | 5.4 s | 0.15 s | 0.6 MB |
| 1,000 entities, 5,013 ticks | 0.90 s | 61 s | 2.4 s | 6 MB |
| 300 crates, 2,110 ticks | 0.25 s | 2.3 s | 0.17 s | 5.5 MB |

Notes make a play 5 to 70 times slower, so they cannot be always on. Little was done to make them faster.

## What it would ask of the engine

- `world.bodies` and `world.state` become types that wrap the old ones. Replacing the whole state is written
  `*world.state = ...`, and `for ... in &world.bodies` needs `.iter()`.
- The line is where the rules took the entity, not where they wrote in it. A helper such as `walk`
  hides who called it.

## Not measured

- Faults written by somebody else, a large game, several levels, menus, saved games, and other systems than Linux x86-64.

## Does it help an agent

16 agents of the same model (Claude Opus 5.6), each alone with a copy of a game of about 450 lines in 8 files (`trial/keep`)
and one of 8 new faults: one agent with the `why` command and one without. All got the same report of what a
player sees. None was told that the fault was put on purpose. A repair is right when the five logs play as in the game without the fault.

| | With `why` | Without |
|---|---|---|
| Removed what was reported | 8 of 8 | 8 of 8 |
| Five logs as in the good game | 6 of 8 | 6 of 8 |
| Tool calls, all 8 | 22 | 23 |
| Tokens, all 8 | 404,050 | 399,782 |
| Seconds, all 8 | 122 | 118 |

Both arms missed the same two, and the trial is to blame. Fault 5: the pond was made too large, and both agents instead let the fire burn
who is wet; no comment said that water protects. Fault 7: a line that gave a key had taken the place of
one that gave gold; both removed the key, and nothing told them about the gold.

The game was too easy to tell more: 2 to 4 tool calls were enough for each repair, with or without `why`. The trial says
nothing of a game too large to be read at once, and there is none yet. How much each agent used `why` was not recorded.

`trial/make.py` makes the copies; its paths are those of the computer where it ran.

## Found on the way, in `main` too

A game with physics stops when its rules remove a crate in the first tick: Rapier 0.36.1 panics in
`island_manager/persistent.rs:508`, `index out of bounds`. Seen with `lift/scenes/flat.json` and `crate_01`.
