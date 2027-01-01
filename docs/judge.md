# The judge of light

`judge` tells an agent where the picture of the engine is wrong, how much, and because
of which light. It follows paths of light at random in the processor (`crates/forja-judge`), so it needs
no graphics card, does not depend on the one there is, and computes the light with no code of `forja-render`, which only
gives it the scene and the picture to compare.

    cargo run --profile optimized -p minimal -- judge SCENE.json --inputs INPUTS.json --tick 300 \
        --reference SCENE.ref --out SCENE.png

- `levels_off` is the number to make smaller: levels of a screen, from 0 to 255, by zones of 24 pixels.
  Below `levels_of_noise` it says nothing; `--paths` four times larger halves the noise.
- `things` and `zones` say the entity, whether it is too bright (`brightness` above 1) or too dark, which
  light is wrong and where. The worst go first.
- `--reference` keeps the right light. Change the engine or `look`, call it again with the same file, and
  only the fast picture is drawn. It is computed again by itself when a thing, a light or the camera
  changed.
- `--bounces N` stops the right light after so many bounces. The number with which the picture of the
  engine is nearest says how many it is missing.
- `--out` has the right picture on top, then the one of the engine, and the difference 4 times stronger.

No game uses it while it is played.

As a library: `Judge::picture` is the right light of a frame, `Judge::arriving` the light from all
sides at any place, `Renderer::light` the light of the engine, and `compare` tells how
they differ.

`Judge::arriving_each` has the light of each `Source` apart: the colours of the sky, the sun in any
direction, each lamp and what shines by itself, as if each one were white. With their colours they add up
to the same light, so a colour may change without following any light again. `Zones` keeps what arrives at
all the surfaces of a level, so that a path ends at the first thing that it meets: there is far less noise
where light only gets in through a door.

`Judge::prepare` computes the light from all sides of a whole level from the cameras of some plays, as a
`PreparedLight` that goes to a file. It looks from those cameras at what they may see, follows light from
there, and puts cubes of places in the air, finer where one cube is more than 3.5 percent wrong, up to
2,500. Then it fits the light of the places to all that it followed, so what is behind a wall counts little.

## What is right here

Light travels as in the real world, with as many bounces as it has. The sun, the lamps, the sky and
how a surface shines are the ones of the engine (`light.wgsl` and `model.wgsl`), so that only the light is
judged. That includes a sun without size, lamps whose size only widens their highlight and that end at their
`reach`, and a surface that adds its shine to its colour.

Fog is air that light crosses. With `lit`, it takes light on the way between things and from a lamp to what
it lights, and sends it on to other sides, as many times as it does, so it has rays and shadows. Without
`lit`, it adds its colour to every ray, also in reflections. The sun, the sky and `ambient` are the light that
arrives at each place of the scene: fog takes nothing from them, and covers the sky only for the camera and
only with `lit`.

A material of the game is followed on shapes, models and cloth. The judge reads its WGSL and runs it on the
processor: `surface`, `light`, `corner`, its numbers and its images, with the exact pixels of the largest copy
of each image. `dpdx`, `dpdy` and `fwidth` compare it with two places beside, much closer than the pixels of a
screen, so an edge that `fwidth` makes smooth is sharp. A scene with many of them takes about twice the time.
Corners go their whole way at every distance, and the surface turns with them: where the engine leaves that out
because it is small, the difference counts. One that uses `softness`, `oil`, `at.rest` or `at.pressed` is not
followed, and the answer says so.

Cloth has the folds that the engine draws between its points, on the bone that carries it, and what broke has
its pieces.

A leaf whose normals look away from its triangles takes light on the side where they look, as in the engine.
Its shine is not seen from behind.

What it does not know is debt E200:

- Not seen, and left out of both pictures: water, pools, particles, smoke, sprites, puppets, maps, hair, labels
  and texts. The answer lists them in `left_out`.
- A material of the game with `sees_behind` or `fills`, or that reads its grid, `light_from` or `view`, is not
  followed. Nor is one with `corners` on models in many places with more than 5 million triangles in all.
  What has it is there without it, as a plain shape or as the file of its model says, in both pictures.
  `left_out` has `the material` and its name.
- `look.films` are left out of both pictures.
- `Judge::arriving_each` and `Judge::prepare` follow light as if there were no fog.
- It compares one picture alone, with each lamp lighting every pixel.
- `auto_exposure` is not followed: both pictures are shown with `look.exposure`.
- The occlusion texture of a model is not used: its shape already hides the light.
- See-through surfaces let through what is not opaque, also in shadows, where the engine lets all of it.
- A mirror that sends the light of a lamp to a matt surface makes bright dots, which take many paths.

A ground of heights is followed at its full detail, also far away, and a model in many places is kept once,
so 20,000 plants of 13,000 triangles fit in the memory. A library that has them, or materials of the game,
calls `Judge::of_art`.

`tests/known.rs` checks it with scenes that have an exact answer, and `tests/engine.rs` with the light of
the engine that does not bounce. `tests/materials.rs` runs materials of a game in both and compares them.
`tests/soft.rs` does so with cloth and what broke. `tests/ground.rs` checks that ground and models in many
places have the light of their triangles one by one.
