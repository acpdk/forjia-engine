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

## Found: what a rough surface reflects, and how dark a corner is

`seek` also learns from pictures: `PICTURES=FOLDER ... seek reflect 100 1` reads `reflect.train` and
`reflect.unseen`, with what the engine knows of each pixel and the right light of the judge. `matt` does the
same for contact shade. `Target::from_pictures` says what is in a file. They learnt from 8 heaps of boxes
and balls at random, and balls in the open.

- `mirrored_sky` mixes the light of the things around with that of the sky. The share of the things was the
  roughness; now it is `min(roughness * ratio, 0.9246)`, where `ratio` is how much brighter they are than the
  open sky.
- `contact_at` becomes `min((2.3523 - 1.3963 * shade) * shade + 0.044, 1)`, but only with `bounced_light`,
  which already knows of corners. Without it, that was worse in 2 of 6 pictures.

Both forms cannot make light: with the same light on all sides they give that light. The first formulas
that the search found had no such limit and hid what other parts lack by adding 10 to 20 percent of light.

## With the judge

`levels_off` with `bounced_light` and `mirrors`, before all the changes of this page and after them:

| Scene | Before | After |
|---|---|---|
| 6 new heaps, that nothing here had used | 11.2, 16.5, 10.0, 13.0, 20.4, 13.6 | 4.5, 9.4, 5.3, 9.8, 6.7, 7.5 |
| Courtyard by day, 3 cameras | 6.7, 5.3, 3.9 | 4.7, 3.8, 2.7 |
| Courtyard by day, near a vase and near goblets | 6.3, 6.1 | 4.0, 4.0 |
| Courtyard by night, 2 cameras | 3.5, 3.4 | 2.7, 2.8 |
| Closed room with a lamp, without and with `room` | 18.7, 13.8 | 14.1, 9.9 |
| Balls in the open, day and dusk | 1.3, 1.9 | 0.7, 0.9 |

Balls in the open are 0.1 worse with the formula of what is reflected than without it.

With a camera that moves 2.5 cm in each of 8 pictures, the mistake of a zone changes 6 to 13 percent less from
one picture to the next one than before, in 4 scenes.

## Tried and left out

`seek sky` seeks what a rough surface reflects of a sky. For the same cost it goes from 7 levels to 5.7,
and it is still far off with skies that it has not seen, so the engine does not use it.

## What is new and what is not

To seek formulas by changing programs is known: "Genetic Programming for Shader Simplification" (2011) and
"genBRDF" (2014). The formulas above, and to count flicker in its mark, came from here; no search
of what others published was wide enough to say that nobody did the same.

With the software driver a picture takes the same time as before, also when metal fills it: one instruction
fewer is not seen.

Not measured: the time on a real graphics card, flicker in a moving picture (only in the formula), and cloth and hair, which have their own reflection.
