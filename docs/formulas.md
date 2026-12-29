# Formulas of light found by a search

`crates/forja-judge/examples/seek.rs` seeks formulas by itself. It writes small programs at random,
changes them, tunes their numbers and keeps the best one of each cost.

    cargo run --profile optimized -p forja-judge --example seek -- share 60 1

It prints what is used today, and then a list from the cheapest formula to the most exact one, in WGSL.
Another last number gives another search. The answer is plain arithmetic: no table, no texture, no
network, nothing of one maker.

## The mark of a formula

- `mean`: how far it is from the right light, in levels of a screen from 0 to 255. The right light is
  computed with 4096 rays for each place.
- `largest`: the largest mistake.
- `flicker`: how much the mistake changes when the surface turns 2 degrees. A mistake that stays the same
  is not seen to move.
- `cost`: instructions; a root, a power or a reciprocal counts as 4. It is a count, not a time on a card.
- `unseen`: the same marks in places and with materials that the search never sees.

A new target needs its right answer, its inputs and its cases in `seek/target.rs`.

## Found: how much a surface reflects (`reflected_share` of `model.wgsl`)

| Formula | Cost | Mean, unseen | Largest, unseen | Flicker, unseen |
|---|---|---|---|---|
| Karis 2014, used before | 14 | 9.0 | 47 | 0.81 |
| The same form, tuned again here | 12 | 5.9 | 40 | 0.82 |
| Narkowicz 2014, polynomial | about 19 | 3.9 | 32 | 0.73 |
| Found, the cheap one | 7 | 3.7 | 18 | 0.63 |
| **Found, in the engine** | 13 | 1.9 | 11 | 0.52 |

The one before made metal up to a sixth darker than it is seen from the front.

## Found: contact shade does not go on reflections

Reflections were multiplied by the contact shade. The judge compared in 11 pictures that, its root, the
formula of Lagarde (2014) and nothing: nothing was the best in all of them, because what hides the sky from
a mirror sends light too. Without `bounced_light` it was the best in 5 of 6. The occlusion texture of a
model still darkens its reflections, because the judge does not see what is only drawn there.

## With the judge

`levels_off` in scenes that no search used, before and after both changes:

| Scene | Before | After |
|---|---|---|
| Courtyard by day, 3 cameras | 6.7, 5.3, 3.9 | 5.6, 4.3, 3.4 |
| Courtyard by day, near a vase and near goblets | 6.3, 6.1 | 4.7, 4.7 |
| Courtyard by night, 2 cameras | 3.5, 3.4 | 3.2, 3.2 |
| Closed room with a lamp, without and with `room` | 18.7, 13.8 | 16.0, 12.4 |
| Balls in the open, day and dusk | 1.5, 0.9 | 0.7, 0.7 |

## Tried and left out

`seek sky` seeks what a rough surface reflects of a sky. For the same cost it goes from 7 levels to 5.7,
and it is still far off with skies that it has not seen, so the engine does not use it.

## What is new and what is not

To seek formulas by changing programs is known: "Genetic Programming for Shader Simplification" (2011) and
"genBRDF" (2014). The formula above, and to count flicker in its mark, came from here; no search
of what others published was wide enough to say that nobody did the same.

With the software driver a picture takes the same time as before, also when metal fills it: one instruction
fewer is not seen.

Not measured: the time on a real graphics card, flicker in a moving picture (only in the formula), and cloth and hair, which have their own reflection.
