# Experiment: physics with many things

Not for `main`. It measures where a tick with physics goes and tries improvements. The computer was a
cloud server with 4 cores and no graphics card; times move about 10 to 30 percent from one run to the next.

    cargo build --profile optimized -p crowd              # add `--features cores` for several cores
    target/optimized/crowd <scene> <count> [ticks] [repeats]
    target/optimized/crowd slow     # slow things that must not be stopped
    target/optimized/crowd audit    # finds what the physics do wrong, without a picture

Scenes: `stacks`, `heap`, `balls`, `asleep`, `walkers`, `pieces`, `2dheap`. Settings of Rapier are in the
environment (`tune` in `engine.rs`): `CALM=0` turns off the second change, `CORES` and `MANY` choose the threads.

## What it found

- **Copying was the largest cost of what rests.** Every tick compared and copied every entity, with a search
  by name for each. `changed` and `report_all` walk both sorted lists once and skip what sleeps. The hash
  stays the same with `CALM=0`.
- **A heap of pieces never slept.** Rapier puts what touches to sleep only as a whole, and 2 to 30 pieces
  that tremble kept up to 3,000 awake. `calm_down` and `Votes` let those that stay within 5 cm sleep when
  all but 1 in 50 of the others do. More iterations, softer or harder contacts, exact contacts in every
  step and damping did not solve it.
  It uses `persistent_island_of`, which Rapier marks as hidden: it may change in an update.
- **Several cores give the same hash** (1, 2 and 4) and are up to 2.3 times faster with 1,000 or more heavy
  things awake, but slower with less: a step of 300 boxes took 40 percent more in the build with threads.
- **Fewer iterations** (3, 2, 1 of 4) save little and things take longer to rest.
- **Starting asleep** made things fall through the floor. `ASLEEP=1` is left only as proof.
- A character costs about 17 microseconds in each tick, more than anything else that moves.

Not measured: ARM, Windows, macOS, a browser, phones. Triangle meshes: the engine has no such collider.
