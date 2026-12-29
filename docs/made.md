# Things made by a program: `.made` files

An experiment, on its own branch. Instead of a `.glb` with triangles and images, a model can be a short
program that says, for any place, how far the surface is and how it looks. Name it in `models` like any
other: `"rock": "rock.made"`. `"rock2": "rock.made?seed=2"` is another thing of the same kind.

The engine finds out by itself, from the program, which part of it becomes triangles, which part
becomes relief in each pixel, and which part is too small to be seen. Write the thing with all its
detail, down to a millimetre. Never write levels of detail, and never leave out small things because
they are small.

## What to write

The language is the arithmetic of WGSL. Every file has these two functions, and any others that you
write:

```wgsl
// Metres from the place `p` to the surface: negative inside, positive outside. Y is up.
fn shape(p: vec3f) -> f32 {
    let lump = ball(p, 0.4) + 0.06 * fbm(p * 3.0, 5);
    return lump + 0.002 * fbm(p * 60.0, 3);
}

// How the surface looks at `p`. `n` is where it faces (`n.y` is 1 on top). `open` is 1 where nothing is
// near, and goes to 0 inside cracks and corners.
fn skin(p: vec3f, n: vec3f, open: f32) -> Skin {
    let worn = smoothstep(-0.3, 0.3, fbm(p * 8.0, 4));
    let color = mix(rgb(0x5b4a3a), rgb(0x9a8468), worn) * mix(0.5, 1.0, open);
    return Skin(color, 0.9);        // sRGB colour, roughness, and 1 as a third number for metal
}
```

- One metre is 1.0. The thing is placed by the box around it, so it may be anywhere near the origin.
- `let`, `var`, `const`, `if`, `for`, `return`, `fn`, `vec2f`, `vec3f`, `vec4f` and `.xyz` are as in
  WGSL. A `for` needs a fixed number of turns. There are no arrays, no `while` and no `break`.
- Every number is a float: `7 / 2` is `3.5`.
- `seed` is a number that changes from one thing to another of the same kind. Add it to the place that
  noise gets, as in `noise(p * 2.0 + seed)`.

| Group | Functions |
|---|---|
| WGSL | `abs min max clamp saturate mix step smoothstep select floor ceil round fract sign sqrt pow exp log sin cos tan atan atan2 length distance normalize dot cross radians`. Also `mod(a, b)`, which is never negative |
| Noise, from -1 to 1 | `noise(p)`: soft lumps about 1 / scale metres wide. `fbm(p, octaves)`, `fbm(p, octaves, gain)`: lumps with smaller ones on them. `ridge(p, octaves)`: sharp crests, from 0 to 1 more or less. `noise3(p)`: three at once, to bend a place |
| Cells | `cells(p)`: space cut in irregular cells. `.dist`: to the middle of its cell (0 to 1). `.edge`: to the border (0 at it, about 0.3 far from it). `.id`: a number from 0 to 1 of each cell. `.at`: the middle |
| Chance | `hash(v)`: a number from 0 to 1 for a `vec3f`, such as `hash(vec3f(row, column, 3.0))` |
| Solids | `ball(p, radius)`, `oval(p, half_size)`, `box(p, half_size, round)`, `cylinder(p, radius, half_height, round)`, `capsule(p, a, b, radius)`, `capsule(p, a, b, radius_a, radius_b)`, `ring(p, radius, thick)`. Around Y, in the middle of `p`. Move one with `p - vec3f(...)` |
| Drawn | `outline(q, a, b, c, ...)`: metres to a flat shape with those corners, all `vec2f` that are numbers, up to 40. Three uses: turned things, such as a vase or a column: `outline(vec2f(length(p.xz), p.y), ...)`; the outline of a thing seen from the front, cut to its depth: `meet(outline(p.xy, ...), abs(p.z) - 0.1)`; two or three outlines that `meet` |
| Bent | `tube(p, a, b, c, ..., radius)`: a round tube that goes smoothly through those `vec3f`: handles, roots, ropes, branches |
| Together | `join(a, b, soft)`, `cut(a, b, soft)` (a without b), `meet(a, b, soft)` (where both are). `soft` is the metres in which they melt into each other, and may be left out |
| Places | `turn_x(p, degrees)`, `turn_y`, `turn_z`. `abs(p.x)` mirrors |
| Colour | `rgb(0x8a7f70)` |

## How to get a good one

1. **Large shape first, with a few solids.** Bend the place before you use it, so that nothing is
   perfect: `let q = p + noise3(p * 1.5 + seed) * 0.08;`.
2. **Then relief of every size**, each added to the distance: what tells the material apart (layers,
   fibres, joints, dents), then broken edges, then grain. Stretched places give fibres and layers:
   `fbm(p * vec3f(3.0, 40.0, 3.0), 4)`. To add to the distance makes a hollow, to take from it a bump.
   Relief of height `h` and `s` lumps in a metre looks steep when `h * s` is above 0.5: keep it below
   0.3 for most of them.
3. **The colour follows the same causes.** Dirt where `open` is low, moss or dust where `n.y` is high,
   paler edges, stains that run down (`p * vec3f(4.0, 0.6, 4.0)`), and always some change that is
   large, one that is medium and one that is fine. Write a `fn` for a crack or a joint and use it in both
   functions: the work is done once.
   A `fn` may give a `vec4f` with what `shape` and `skin` both need: the distance to the wood and to the
   bark, or the `hash` of the brick. `skin` then knows what it paints: mortar and not brick, wood and not
   bark.
4. **Repeat with `floor`, not with loops**: `let row = floor(p.y / 0.2);` and
   `let y = p.y - (row + 0.5) * 0.2;`, with `hash` of the row to make each one different. The solid in
   each part must end before its border. Where one is missing, give the distance to that border and never
   a small number. `meet` all of it with a `box`, because what is repeated must end.
5. Keep the distance honest: if you stretch a place by 2 before a solid, divide the result by 2.

`cells` costs as much as twenty `noise`; use up to four. Each octave is one `noise`; up to 60 in the
whole file is fine. `skin` gives colours as light as a real surface: dull ones, few above 0xc0.

---

The rest is for whoever works on the engine: an agent that writes things does not need it.

## How it works

`crates/forja-made` reads the program into one graph of operations, and everything comes from it:

- **Triangles**: space is halved only where the distance says that there may be a surface, down to a cell
  that gives about 500,000 triangles (`?triangles=N` changes it). The engine then groups them in patches
  with several levels, as with any model.
- **Relief**: the graph is written as WGSL with its exact slopes, so the light sees the surface of the
  program and not that of the triangles. All programs share a noise of 2 MB.
- **Tiles**: what the program says is kept, so that it is not asked again in every pixel of every picture.
  `tiles.rs` cuts the space of the model in cubes, with texels about as wide as the pixels, and draws the
  surface of each cube once. All things share 104 MB of tiles, and those that nobody sees leave their place.
  When there is no room everything gets a little coarser. After a sudden move, a picture draws only some of
  the missing ones, the coarsest first, and each one appears little by little. The few pixels that no tile
  shows, deep in folds, still ask the program.
- **Detail that is too small**: the compiler knows how fast each value changes, so noise that no longer
  fits in the pixel fades, thresholds widen, and what is lost becomes roughness. When a cell of the
  triangles is smaller than a pixel, the colour comes from the vertices and the program does not run.
- **Collisions**: with `"physics": {"motion": "fixed", "as_model": true}` a thing collides as it is drawn.
  What is `fixed` or `kinematic` collides with its surface, in triangles that are small only where it
  bends. What is `dynamic` is filled with up to 16 solids without hollows: it starts as one around the
  whole, and the one that covers the deepest air, which the program knows, is cut in two through it. So a
  ball rests inside a bowl and a ring falls around a post. A character walks on it with its own `shape`.
  All of it is the same to the last bit in every play and on every system. In a scene without `as_model`
  nothing changes. Cloth and hair still touch the `shape`.

It uses no compute shader and nothing that only some cards have.

## What was measured

In a cloud machine with 4 cores and no graphics card: `cargo run --profile optimized -p forja-made
--example measure FILE` and `-p forja-render --example approach FILE`. The scan is `boulder_01` of Poly
Haven, with images of 4096.

| | `rock.made` | Scan |
|---|---|---|
| On disk | 2.5 KB | 43 MB |
| In memory, images not compressed | 13 MB, and 106 MB for all | 273 MB |
| Ready to draw | 4.9 s | 2.3 s |
| Picture of 960 by 540, filling the screen | 114 ms (472 ms without tiles) | 167 ms |
| Whole on the screen | 87 ms (274 ms) | 82 ms |
| Far, at 5 times its size | 34 ms (40 ms) | 31 ms |
| Slowest picture after going suddenly from afar to fill the screen | 395 ms | 182 ms |
| Largest change in one picture while coming nearer, against those around it | 1.25 times | 1.31 times |

- Filling the screen, the wall takes 189 ms, and 463 ms without tiles; the trunk 131 ms and 291 ms; the
  amphora 131 ms and 338 ms.
- After that sudden move, the picture is as slow as without tiles or faster, and blurred at first: it is
  whole after some 20 pictures, a third of a second.
- Against the program in every pixel, tiles are as near to a picture with 16 times as many pixels, but up to a
  quarter softer from very near.
- The middles of triangles are under 0.8 mm from the true surface in half of the rock, and under 3.5 mm
  in 99%. With 71,000 triangles: 1.5 mm and 9 mm.
- What others touch has from 4,000 to 9,000 triangles for each of the five things of the tests, against the
  250,000 or more that are drawn. Half of it is under 0.6 mm (amphora) to 3.9 mm (trunk of 3 m) from the
  true surface, and 99% under 3.5 mm to 15 mm; the ground of 14 m, under 35 mm. The solids of what falls
  stick out more: half under 4 mm in the rock of 1.8 m, 90% under 20 mm, and 65 mm in its worst hollow.
- To prepare a thing for collisions takes from 1 to 1.6 seconds, once for each program. In a tick, a ball
  on it takes about 0.01 ms, a character that climbs over it 0.3 ms, 3.6 at worst, and one thing that falls
  on another 0.1 to 0.5 ms, 4 at worst. 60 rocks and amphoras that fall together take 5 ms, and 18 at worst;
  as boxes, 0.05.
  `-p forja-core --example forms crates/forja-made/tests` measures it.
- A texel of a tile costs from 1,700 to 8,400 operations and from 7 to 56 reads of the noise, but only once.
- Three agents that had never seen the format, each with the guide of one format, made a trunk, an amphora
  and a wall. A judge that did not know which was which gave 6.3 of 10 to programs, 6.5 to drawings, 5.2 to
  lists of steps, and 8.8 to scans. Programs could say colours of parts, bricks that are missing and curved
  handles, which the others could not. `outline` and `tube` came from the drawings. It is a small test.

Still to measure on real cards: milliseconds of each picture, those after a sudden move, and the time
drivers take to compile these long shaders.

## What was known and what is not

Known: surfaces as distances, surface nets, relief from noise, automatic slopes, fading noise by the size
of the pixel (Dorn and others, 2015), skipping parts of a program by intervals (Keeter; Barbier and
others, 2025), and models that write distances (vibe-sdf, Proc3D). We found nobody who joins them so that
one short text by an AI gives triangles, relief of each pixel and collisions, with the detail chosen by
the compiler and no special hardware. The search was short, so this is not proof that nobody did.
