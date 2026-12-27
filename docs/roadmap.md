# Roadmap

## 0.1: the loop

Write a scene, check it, play it, compare it and see it, all without a window. This is the current
state.

## 0.2: a game a person can play

- A window with every input device, through SDL3, in one crate (`forja-platform`): keyboard, mouse,
  controllers, wheels, pedals and flight sticks. It is the only crate that may contain `unsafe`.
- Analogue inputs, recorded in the input log like the actions.
- Force feedback for wheels: constant force, spring, damper and friction, not only rumble.
- Lowest latency by default: input is read right before the tick that uses it, at most one frame
  waits for the screen, and the delay from input to picture is measured and reported.
- glTF models, PNG textures, text on screen and sound.
- Equal results proven on Windows, macOS and Linux.

## 0.3: an engine of ForjIA

- The twelve operations of ForjIA's engine contract, and `engine-forjia` in ForjIA.
- Physics with Rapier in its deterministic mode.
- Web build.
