# ForjIA Engine

A game engine written for AI agents, in Rust on [wgpu](https://wgpu.rs). There is no editor: an
agent writes a level as text and rules as code, plays the game without a window and reads the
result as JSON. It is meant to become one of the engines of [ForjIA](https://github.com/acpdk/forjia).

**State: early.** It draws flat-coloured boxes, balls and capsules, moves them with physics in
2D or 3D, and plays two small examples, in a window or without one. It has no sound, models,
textures or text yet, and ForjIA cannot use it yet. What comes next is in [docs/roadmap.md](docs/roadmap.md).

## Try it

You need [rustup](https://rustup.rs), CMake and a C compiler, which build SDL the first time. On
Ubuntu or Debian, `sudo sh scripts/install-linux-packages.sh` installs every package, a software
graphics driver included.

```sh
cargo run -p minimal -- run games/minimal/scenes/arena.json \
    --inputs games/minimal/inputs/win.json --expect won
cargo run -p minimal -- capture games/minimal/scenes/arena.json \
    --inputs games/minimal/inputs/win.json --tick 220 --out arena.png
cargo run --release -p minimal -- play games/minimal/scenes/arena.json \
    --bindings games/minimal/bindings.json
```

| Command | What it answers |
|---|---|
| `schema scene\|input\|bindings` | JSON Schema of the format, the actions and axes of the game and its ticks per second |
| `check SCENE [--inputs FILE] [--bindings FILE]` | The mistakes of the first file that has any, each with its place and how to fix it |
| `run SCENE --inputs FILE [--expect won\|lost\|playing] [--entity ID]` | How the game ended, its events and state |
| `verify SCENE --inputs FILE` | Whether two plays are identical, or the first tick that differs |
| `capture SCENE --inputs FILE --tick N --out FILE.png [--width W] [--height H]` | What the camera sees at a tick |
| `play SCENE --bindings FILE [--ticks N] [--vsync] [--fullscreen] [--force PERCENT] [--reverse-force]` | Opens a window for a person to play; how the game was when it closed. Escape closes it unless the bindings use that key |
| `devices [--watch SECONDS]` | The gamepads, wheels and joysticks connected, the names of their controls, the forces they can do, and which ones move while it watches |

Every command prints one JSON object (`ok`, `summary`, `data`, `warnings`, `next`) and exits with
0 (ok), 1 (the check failed), 2 (bad input) or 3 (no graphics driver or no screen).

## Controls

A game names what a player does: actions, such as `jump`, and axes, such as `steer`. `bindings.json`
says which keys, mouse, gamepad, wheel, pedals or joystick do it; `schema bindings` explains the
format and [the example](games/minimal/bindings.json) uses it. Gamepad buttons have the same names on
every brand. The controls of wheels and joysticks have numbers that depend on the model:
`devices --watch 10` shows them while somebody moves each one.

SDL knows most wheels by their maker and model. When yours appears as `joystick`, use `joystick:` in
the bindings, or set `SDL_JOYSTICK_WHEEL_DEVICES=0xVVVV/0xPPPP` with its USB numbers. No wheel or other
real device has been tried yet; the tests use simulated ones.

### Force feedback

`Game::forces` says what the player should feel after each tick: a push to a side, a spring to the
centre, a damper, friction, and rumble for gamepads. `run` shows it for the last tick,
so an agent can check it without a wheel; use an input log that ends at the moment of interest. SDL
drives the motors, on Linux and macOS with its own driver for the older Logitech wheels, and with the
system's for the rest.

- `play` uses half of the device's force unless `--force` says otherwise. **Start low with a strong
  wheel and keep the hands clear the first time.** `--reverse-force` is for a wheel that pushes to the
  wrong side.
- Forces stop when the game ends, and when another window is in use. Those of a wheel also stop by
  themselves half a second after the game stops responding; [debt](docs/debt.md) E12 and E13 say when
  that is not certain.
- On Linux the system must have a driver with force feedback for the wheel, such as `hid-logitech`
  or `hid-tmff2`, and let the user write to it. `devices` shows the forces that can be used; when it
  shows none for a wheel with a motor, look there.

## Physics

A scene chooses 2D or 3D and its gravity, and each entity says what moves it:

```json
"physics": {"space": "2d", "gravity": [0, -9.81, 0]},
"entities": [
  {"id": "floor", "position": [0, 0, 0], "size": [20, 1, 1], "color": [0.2, 0.2, 0.2],
   "physics": {"motion": "fixed"}},
  {"id": "ball", "shape": "ball", "position": [0, 5, 0], "size": [1, 1, 1], "color": [1, 0, 0],
   "physics": {"motion": "dynamic", "bounce": 0.8}}
]
```

- `fixed` never moves, `dynamic` falls and collides, `kinematic` only follows its velocity and pushes.
  `schema scene` explains the other fields: `sensor`, `density`, `friction`, `bounce`, `turns`, `fast`.
- Rules write plain fields: `body.velocity` to walk or jump, `body.position` to teleport. Removing an
  entity from `world.bodies` or adding one is enough. After the rules of a tick, the physics move
  everything.
- `World::touching` and `World::began_touching` say what collides, and `World::cast_ray` what is on
  the way, such as the ground under the feet.
- Nothing goes faster than 400 metres per second. Below 60 ticks per second collisions get worse.

[The lift example](games/lift/src/lib.rs) plays a 2D and a 3D level with the same rules:

```sh
cargo run --release -p lift -- play games/lift/scenes/full.json --bindings games/lift/bindings.json
```

## Fast builds and final builds

| Build | Command | For |
|---|---|---|
| Development | `cargo build` | Making the game. Libraries are optimized once; after that only your change is compiled |
| Final | `cargo build --release` | Shipping it. Everything is optimized together, which is slow |

Both builds play the same: the tests compare the same recorded result in each.

## Where things are

| Path | What |
|---|---|
| `crates/forja-schema` | Scene, input and bindings formats, limits and diagnostics |
| `crates/forja-core` | World, fixed ticks, seeded randomness, replay check |
| `crates/forja-physics` | Collisions and movement; the only crate that uses Rapier |
| `crates/forja-render` | Pictures, in a window or without one; the only crate that uses wgpu |
| `crates/forja-platform` | The window and the input devices; the only crate that uses SDL and `unsafe` |
| `crates/forja-cli` | The commands above, for any game |
| `games/minimal` | The example: collect the coins, avoid the guard |
| `games/lift` | Physics: ride the lift, push the crates, in 2D and in 3D |

How the parts fit and why: [docs/architecture.md](docs/architecture.md).

## License

[Apache-2.0](LICENSE). Keep the [NOTICE](NOTICE) in derivative works.
