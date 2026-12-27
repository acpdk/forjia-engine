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
| E14 | `Body::overlaps` compares the boxes as if they were not turned, and treats balls and capsules as boxes | `World::touching` answers it exactly in a scene with physics | Low | 0.3 |
| E15 | A ball or capsule costs about 15 times more to draw than a box with the software driver: 10,000 balls take half a second at 640x360 in a development build | They have no index buffer | Low | 0.3 |
| E16 | A tick in which thousands of entities hit each other for the first time takes several times longer than the others: 4.4 ms with 1,000 in 3D and 76 ms with 10,000, on one core of a server | One thread keeps the result the same everywhere | Medium | 0.3 |
