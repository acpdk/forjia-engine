# The judge of light

An experiment. `judge` tells an agent where the picture of the engine is wrong, how much, and because
of which light. It follows paths of light at random in the processor (`crates/forja-judge`), so it needs
no graphics card of any kind, gives the same on every one, and shares no code with `forja-render`.

    cargo run --profile optimized -p minimal -- judge SCENE.json --inputs INPUTS.json --tick 300 \
        --reference SCENE.ref --out SCENE.png

- `levels_off` is the number to make smaller: levels of a screen, from 0 to 255, by zones of 24 pixels.
  Below `levels_of_noise` it says nothing; `--paths` four times larger halves the noise.
- `things` and `zones` say the entity, whether it is too bright (`brightness` above 1) or too dark, which
  light is wrong and where. The worst go first.
- `--reference` keeps the right light. Change the engine or `look`, call it again with the same file, and
  only the fast picture is drawn. It is computed again by itself when a thing, a light or the camera
  changed.
- `--out` has the right picture on top, then the one of the engine, and the difference 4 times stronger.

As a library: `Judge::picture` is the right light of a frame, `Judge::arriving` the light from all
sides at any place, `Renderer::light` the light of the engine, and `compare` joins them.

## What is right here

Light travels as in the real world, with as many bounces as it has. The sun, the lamps, the sky and
how a surface shines are the ones of the engine (`light.wgsl` and `model.wgsl`), so that only the light is
judged. That includes a sun without size, lamps that end at their `reach`, and a surface that adds its
shine to its colour.

- Not seen, and left out of both pictures: fog, water, particles, smoke, sprites, maps, pieces, cloth,
  hair, labels and texts. The answer lists them in `left_out`.
- `steady` is off while it compares, and so is `many_lamps`, which needs it. `drawn` is not understood.
- The occlusion texture of a model is not used: its shape already hides the light.
- See-through surfaces let through what is not opaque, also in shadows, where the engine lets all of it.
- A mirror that sends the light of a lamp to a matt surface makes bright dots, which take many paths.

`tests/known.rs` checks it with scenes that have an exact answer, and `tests/engine.rs` with the light of
the engine that does not bounce.

## Tried: corrections kept for each zone

`examples/corrections.rs` looks at a level from 14 places, keeps for each cell of a metre what the light
from all sides of the engine lacks (`Added`) or by how much to multiply it (`Times`), and looks from 5 other
places. Levels off by zones of 12 pixels, with 48 paths, on 29 December 2026:

| | Noise | Engine | Added | Times | Right light kept (baked) |
|---|---|---|---|---|---|
| Room with a lamp, as learned | 1.0 | 8.6 | 3.6 | 3.9 | 2.8 |
| The same, something large came | 1.0 | 15.9 | 11.9 | 12.0 | 12.6 |
| The same, the lamp in another place | 1.4 | 9.4 | 13.1 | 9.3 | 31.7 |
| Room with sun, as learned | 2.3 | 13.1 | 7.7 | 8.0 | 7.0 |
| The same, something large came | 2.2 | 34.4 | 32.0 | 31.9 | 21.2 |
| The same, the sun on another side | 2.1 | 14.3 | 25.0 | 14.9 | 37.6 |
| The same, the window closed | 1.3 | 11.9 | 27.9 | 12.3 | 99.7 |
| Courtyard with `bounced_light`, as learned | 0.4 | 3.5 | 3.3 | 3.2 | 4.3 |
| The same, something large came | 0.4 | 3.4 | 4.2 | 4.0 | 6.0 |

They help only while nothing important changes. `Added` does harm when the light changes; `Times`
hardly does, but then it does not help either. They take little space, 28 bytes for each cell: 6 kB in a
room and 93 kB in the courtyard. But each took 40 to 50 seconds with 4 cores, and again after a change
of the level: the wait for which baked light was left out.

The numbers above are with the rooms as they are now. Before, they counted 2 bounces, one gain for the
whole room took away most of the mistake, and `judge --bounces 2` showed why. With 6 bounces
(`BOUNCED_TIMES`), and nothing kept, 5 new cameras went from 18.1 to 8.6 levels in the room with a lamp
and from 17.9 to 13.1 in the one with sun. While something moves in a room, its part of the
picture takes twice as long (214 to 439 ms in Mesa's software driver); not measured on a graphics card.
