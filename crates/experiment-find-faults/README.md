# Experiment: a game that looks for its own faults

**Not part of the engine.** From a play that wins, it tries small variations of its inputs until one breaks a
promise of `run --promises`, and then makes that play shorter. It uses the unchanged checker of `forja-cli`.

**Conclusion: go on, with changes.** Variations of a good play and random buttons held for a while find different
faults, so use both. Make the checker faster before anything else.

## What was measured

- 14 faults put on purpose in copies of `minimal` (8) and `lift` in 2D (6). They were committed before the
  search was written. Without a fault, both copies give the hashes of the tests of the real games. The
  promises of `lift` were written for this.
- 5 ways, 8 seeds each, 300,000 ticks at most for each search (3 to 9 seconds on one core of the cloud, without
  a graphics card). 560 searches. Never was a play counted that also breaks the right game.

| Way | Searches that found it | Faults found at least once |
|---|---|---|
| Buttons thrown each tenth of a second | 36 of 112 (32 %) | 5 of 14 |
| Random buttons, each held for a while | 60 of 112 (54 %) | 9 of 14 |
| **Variations of the good play** | **68 of 112 (61 %)** | **10 of 14** |
| Variations that keep what reached something new | 67 of 112 (60 %) | 10 of 14 |
| The same, without a good play | 53 of 112 (47 %) | 9 of 14 |

Searches of 8 that found each fault:

| Fault | Thrown | Held | Variations | Keep new | No good play |
|---|---|---|---|---|---|
| arena 1, easy | 8 | 8 | 8 | 8 | 7 |
| arena 2, easy | 8 | 8 | 8 | 8 | 8 |
| arena 3, medium | 4 | 8 | 8 | 8 | 8 |
| arena 4, medium | 0 | 0 | 0 | 0 | 0 |
| arena 5, hard | 0 | 8 | 6 | 8 | 7 |
| arena 6, hard | 0 | 0 | 0 | 0 | 0 |
| arena 7, very hard | 0 | 8 | 8 | 8 | 7 |
| arena 8, very hard | 0 | 0 | 0 | 0 | 0 |
| lift 1, easy | 8 | 8 | 8 | 8 | 8 |
| lift 2, medium | 8 | 8 | 5 | 7 | 4 |
| lift 3, medium | 0 | 2 | 8 | 3 | 1 |
| lift 4, hard | 0 | 2 | 8 | 7 | 3 |
| lift 5, hard | 0 | 0 | 1 | 2 | 0 |
| lift 6, very hard | 0 | 0 | 0 | 0 | 0 |

- The good play helps with what is far inside a level (lift 3 and 4: 16 of 16 against 4 of 16). Where all is
  near the start it does not.
- The five hardest with 10 times more ticks, only 2 seeds each: held 2 of 10, variations 2 of 10, keep new
  5 of 10. Nobody found arena 8. Plays written by hand break arena 4, 6 and 8, so they can be reached.
- Shorter: the middle play that broke something went from about 500 ticks to 280 and from 4 holds to 2 (variations),
  and from 700 to 276 and from 12 holds to 2 (held). It took 1.2 seconds in the middle, 18 at most. It is not
  always the shortest: the same fault of `lift` ended in 41 ticks or in 565.

## A fault of the real `lift`

Walking against the corner of the lift and jumping in one of 9 ticks throws the player higher: up to 1.96
metres instead of 1.27, in 2D and in 3D. The physics push it up over the corner. It was not put on purpose.
Variations found it in 10 of 10 searches, in 1 to 8 seconds; random buttons, held or thrown, in 0 of 20.
The promise was `velocity.1` at most 5.1 or 5.6; the jump starts at 5. `src/bin/grid.rs` measures it:

```json
{"format": 1, "ticks": 60, "spans": [{"from": 0, "to": 60, "axes": {"x": 1}}, {"from": 38, "to": 39, "actions": ["jump"]}]}
```

`minimal` broke none of its promises in 10 searches.

## The checker is the slow part

Ticks per second of one core: `minimal` 2,140,000 alone and 91,000 with promises (24 times slower); `lift` in 2D
115,000 and 69,000; in 3D 50,000 and 38,000. It writes and reads the state and the bodies as JSON in every tick.
How much faster it could be is not measured.

## What exists already

- Fuzzing with states: [IJON](https://nyx-fuzz.com/papers/ijon.pdf) plays games by watching their state, and
  [Nyx-Net](https://arxiv.org/pdf/2111.03013) starts from saved moments.
- [Go-Explore for games](https://arxiv.org/abs/2209.00570) finds places where a player falls or gets stuck, without
  a good play. [Antithesis](https://antithesis.com/blog/zelda/) finds faults in console games, by its own account.
- Making it shorter is [delta debugging](https://arxiv.org/pdf/cs/0012009), and
  [proptest](https://proptest-rs.github.io/proptest/proptest/state-machine.html) does it with lists of actions.

No technique here is new. What the engine adds is that nothing has to be prepared: every game already is
deterministic, has input logs, names its controls and may have promises. The answer is a file that `run` plays.

## Not measured

- Large games, several levels and menus. Both examples are small, and the good plays last 5 seconds.
- Starting from a saved moment instead of from tick 0. With physics a saved game may go on a hair differently.
- Faults that no promise describes, such as a player who can no longer win.
- The same author, an LLM, wrote the faults and the search, which may favour it.

## Run it

```sh
cargo run --release -p experiment-find-faults --bin experiment-find-faults -- 8 0.3 > found.jsonl  # seeds, million ticks; 6 minutes on 4 cores
cargo run --release -p experiment-find-faults --bin experiment-find-faults -- 3 0.5 clean          # the games without faults
cargo run --release -p experiment-find-faults --bin experiment-find-faults -- 2 3 hard             # the hardest, with more ticks
cargo run --release -p experiment-find-faults --bin experiment-find-faults -- 0 0 hand             # plays by hand; `speed` for the speed
cargo run --release -p experiment-find-faults --bin grid              # the jump at the corner of the lift
```

