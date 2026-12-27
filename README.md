# ForjIA Engine

A game engine written for AI agents, in Rust on [wgpu](https://wgpu.rs). There is no editor: an
agent writes a level as text and rules as code, plays the game without a window and reads the
result as JSON. It is meant to become one of the engines of [ForjIA](https://github.com/acpdk/forjia).

**State: first skeleton.** It draws flat-coloured boxes and plays one small example. It has no
window, sound, models, textures, text or physics yet, and ForjIA cannot use it yet. What comes next
is in [docs/roadmap.md](docs/roadmap.md).

## Try it

You need [rustup](https://rustup.rs). Pictures need a graphics driver; on Linux without a graphics
card, install `mesa-vulkan-drivers`.

```sh
cargo run -p minimal -- run games/minimal/scenes/arena.json \
    --inputs games/minimal/inputs/win.json --expect won
cargo run -p minimal -- capture games/minimal/scenes/arena.json \
    --inputs games/minimal/inputs/win.json --tick 220 --out arena.png
```

| Command | What it answers |
|---|---|
| `schema scene\|input` | JSON Schema of the format, the actions of the game and its ticks per second |
| `check SCENE [--inputs FILE]` | The mistakes of the first file that has any, each with its place and how to fix it |
| `run SCENE --inputs FILE [--expect won\|lost\|playing] [--entity ID]` | How the game ended, its events and state |
| `verify SCENE --inputs FILE` | Whether two plays are identical, or the first tick that differs |
| `capture SCENE --inputs FILE --tick N --out FILE.png [--width W] [--height H]` | What the camera sees at a tick |

Every command prints one JSON object (`ok`, `summary`, `data`, `warnings`, `next`) and exits with
0 (ok), 1 (the check failed), 2 (bad input) or 3 (no graphics driver).

## Fast builds and final builds

| Build | Command | For |
|---|---|---|
| Development | `cargo build` | Making the game. Libraries are optimized once; after that only your change is compiled |
| Final | `cargo build --release` | Shipping it. Everything is optimized together, which is slow |

Both builds play the same: the tests compare the same recorded result in each.

## Where things are

| Path | What |
|---|---|
| `crates/forja-schema` | Scene and input formats, limits and diagnostics |
| `crates/forja-core` | World, fixed ticks, seeded randomness, replay check |
| `crates/forja-render` | Pictures without a window; the only crate that uses wgpu |
| `crates/forja-cli` | The commands above, for any game |
| `games/minimal` | The example: collect the coins, avoid the guard |

How the parts fit and why: [docs/architecture.md](docs/architecture.md).

## License

[Apache-2.0](LICENSE). Keep the [NOTICE](NOTICE) in derivative works.
