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
