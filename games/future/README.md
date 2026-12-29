# Experiment: play a few ticks ahead

Not for merging. Question: does simulating a few ticks ahead, in secret, avoid stutters?

## How it works

- A second play in another thread repeats the inputs of the real one. It is copied (`Simulation::fork`), and
  the copy goes on 30 ticks (0.25 s) as if the player held the same. The real play only sends its inputs.
- The copy leaves the results of pure functions in a table by their inputs (`forja_pieces::Memo`): here, the
  pieces of what breaks and their shapes for the physics. The real play looks there first. A wrong guess leaves
  something that nobody asks for, so it cannot change the game.
- `patient`: after a small change of a stick, the guess goes on for 10 ticks before it starts again.
- `four`: what was not guessed is cut by four threads.

## Results

Linux x86-64, 4 cores at 2.3 GHz, no graphics card, `optimized` profile, 120 ticks per second in real time, an
invented player. Three runs of each; middle of the three. Every mode ended with the same hash of the world.

Longest tick, and middle tick of those in which something breaks, in milliseconds:

| Scene | Now | With this |
|---|---|---|
| Shot that breaks a jar in 64 pieces | 28.7 / 23.6 | 5.3 / 0.9 |
| The same in 12 pieces, the usual number | 14.5 / 5.8 | 1.1 / 0.4 |
| The same in 64, and 300 loose crates | 29.2 / 23.3 | 5.4 / 1.1 |
| Button that breaks it in the same tick, 64 pieces: never guessed, only `four` helps | 51.5 / 50.1 | 11.4 / 10.8 |

- Only keeping the pieces, without guessing: longest 28.7. Only four threads, without guessing: 9.4. Both in an earlier round.
- The other thread takes 0.27 of a core with 60 bodies, and 0.39 with 300 crates more. A copy takes 0.4 to 0.8 ms.
- 1,000 moving crates (tick of 4.5 ms): the guess hardly gets ahead, a full core is spent, and the longest tick goes
  from 48 to 33. 1,800 crates (7 ms): it helps nothing and more ticks may be late (144 before, 275 after; noisy).
- A stick that shakes in every tick: without `patient`, 0.95 of a core with 60 bodies; with it, 0.47. With 300 crates, 0.92, and
  1 of 14 breaks was not ready. One run of each.
- Guessed exactly 30 ticks ahead: 31 of 31 shots, 19 of 19 falls, 0 of 21 buttons. 60 ticks ahead: 4 of 31, 19 of 19, 0 of 21.
- Where the player will be in 0.25 s: middle error 0 m simulating and 0.41 m in a straight line; 1 of 10 is wrong by
  more than 0.83 and 1.39 m. In 0.5 s: 0.71 and 1.91 m; 3.44 and 4.15 m.

Pictures, 640x360, software driver, one run of each:

- A picture in which something breaks in 64 pieces takes 56 to 74 ms; 31 to 43 with the pieces kept; 27 any other. The engine already
  prepares the shaders of pieces when a level loads (`Art::breaks`): without that the first one takes 658 to 1,177 ms, which
  an earlier version of this file wrongly gave as what happens now.
- Light and shadows have no stutters to get ahead of. While something moves they are computed again in every picture: bounced light 646 ms
  in the middle and 730 at 99 %; a room 115 and 171; sun shadows 11.5 and 15.8.

## Not measured

A real graphics card, a phone, Windows or macOS, real players, 2D, a browser (it has no threads here), a light that changes once in a still room,
and loading parts of a level, which `main` does not have.

## Run

    cargo build --profile optimized -p future
    target/optimized/future play none|memo|four|oracle|patient-oracle|four-patient-oracle fire|smash|falls|stick-fire CRATES 30 TICKS
    target/optimized/future predict fire|smash|falls CRATES TICKS
    target/optimized/future draw first none|memo|ahead
    target/optimized/future draw light|room '{"bounced_light":true}'
