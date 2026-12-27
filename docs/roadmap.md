# Roadmap

## 0.1: the loop

Write a scene, check it, play it, compare it and see it, all without a window. Done.

## 0.2: a game a person can play

- Done: a window and every input device through SDL3, bindings in a text file, analogue inputs in the
  input log, input read right before the tick that uses it.
- Done: force feedback for wheels (push, spring, damper and friction) and rumble for gamepads.
- Done: sound by event, music and position, with 2.7 ms buffers, and `listen` to check it without speakers.
- Sounds that last and change with the game, such as an engine, and volume groups.
- The delay from input to picture, measured and reported.
- What a person played, saved as an input log.
- Done: 3D models with their textures, from GLB files.
- Text on screen.
- Equal results proven on Windows, macOS and Linux.

## 0.3: an engine of ForjIA

- The twelve operations of ForjIA's engine contract, and `engine-forjia` in ForjIA.
- Physics with Rapier in its deterministic mode.
- Animated models.
- Web build.
