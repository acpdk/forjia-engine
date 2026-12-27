# Known debt

| Id | What | Why | Severity | Removed in |
|---|---|---|---|---|
| E1 | CI runs only on Linux x86-64, so equal results on other systems are not proven | Keep the first CI short | High | 0.2 |
| E2 | Pictures are only tested with Mesa's software driver | No computer with a graphics card in CI | Medium | 0.2 |
| E3 | The parsers have no fuzzing, and the logic has no mutation testing | First skeleton | Medium | 0.2 |
| E4 | No automatic check of vulnerabilities and licences of dependencies | First skeleton | Medium | 0.2 |
| E5 | `capture` opens the graphics device again for every picture | One picture per command is enough today | Low | 0.3 |
| E6 | `verify` plays twice in one program, so it misses a value read once from the computer, such as an environment variable | Clippy rejects the usual functions; two programs would need a different command | Low | 0.3 |
| E7 | Scene entities have no game-specific properties, such as health | No example needs them yet; an optional field keeps old scenes valid | Medium | 0.2 |
| E8 | Input and forces are only tested with simulated devices; no real wheel, gamepad or joystick was tried, so the side a wheel pushes to and how strong it feels are not confirmed (`--force`, `--reverse-force`) | None available | High | When somebody has one |
| E9 | `play` cannot save what the player did as an input log | An axis changes every tick, and a log holds 1,000 spans | Medium | 0.2 |
| E10 | The delay from an input to its picture is not measured | It needs marks from the screen driver | Medium | 0.2 |
| E11 | On Windows and macOS the game stops while the window is dragged or resized | The system keeps the main thread busy; Linux is not affected | Low | 0.3 |
| E12 | A gamepad keeps shaking for up to 65 seconds when the game stops responding, and no test checks rumble | SDL only ends rumble while the game reads events | Medium | 0.3 |
| E13 | With SDL's own driver for older Logitech wheels, a force may stay on when the system kills the game | That driver sends the end of a force from the game's own process; `SDL_JOYSTICK_HIDAPI_LG4FF=0` uses the system's driver instead | Medium | When somebody has one |
| E14 | `Body::overlaps` compares the boxes as if they were not turned, and treats balls and capsules as boxes | Physics will answer which entities touch | Medium | 0.3 |
| E15 | A ball or capsule costs about 15 times more to draw than a box with the software driver: 10,000 balls take half a second at 640x360 in a development build | They have no index buffer | Low | 0.3 |
| E16 | Sound is only tested with SDL's simulated speakers, and by hand with PipeWire and a virtual device on Linux; the delay until it leaves real speakers is not measured | No sound card in CI | High | 0.2 |
| E17 | Music is whole in memory: 23 MB per minute at 48 kHz, and a compressed file is decoded before its length is checked | It never waits for the disk; 1,200 seconds of sound are accepted | Medium | 0.3 |
| E18 | No sound that lasts and changes with the game, such as an engine, no groups of volume (music, effects) for the player, and no echo | One sound per event covers the example | Medium | 0.2 |
| E19 | Position is only left, right and distance; headphones do not tell front from back | It needs a filter shaped like a head (HRTF) and its measurements | Medium | 0.3 |
| E20 | Speakers connected after a game that started without any are not used | SDL only moves sound that is already playing | Low | 0.3 |
| E21 | Models do not move by themselves: animations, bones and morph targets are left out, so a mesh with bones is drawn as it was before they were attached, and `check` lists them in `ignored` | Static models first | Medium | 0.3 |
| E22 | Every model of the scene is loaded before the game starts, and textures are not compressed in the graphics card | The scenes are small; a 2048 x 2048 texture takes 21 MB | Medium | 0.3 |
| E23 | Metal reflects an even light instead of its surroundings, there are no shadows, and edges are not smoothed | They need more passes over the picture | Medium | 0.3 |
| E24 | See-through triangles of one model are not sorted between them | Sorting is by entity, which is enough for glass and leaves | Low | 0.3 |
| E25 | A small model with millions of triangles on top of each other takes minutes with a software driver, and nothing stops it | The time depends on the graphics card; the triangles of a picture are limited | Medium | 0.3 |
